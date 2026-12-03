//! Settings -> Model router (experimental) as a `SettingsPanel` (deep link `tab:modelrouter`, aliases `router` and `models-router`): a bigger model plans a goal
//! into small steps, lighter models do them, and a stuck one asks the bigger one. This page sets the rules: whether the router is on, the farthest place a
//! model may run (this computer, the network, the internet), each model's role, cost and place, the budget of a run, the strategy and the person's own
//! strategy scripts, and shows the run in progress with a Cancel button. Administrators only. Every change is a hard ask: the sentence is shown on a card and
//! nothing is changed until the person says yes; a script is shown in full first and added only after a trial run (the port does that). Keys: `o` on or off,
//! `m` farthest place, `r` role, `c` cost, `z` place, `e` use a model or not, `u` back to the hints, `b` budget, `s` strategy, `a` add a script, `x` remove
//! a script, `k` cancel the run, Up and Down choose a model.

use iyakki_settings_panel::Gate;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{line, note, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{RouterChange, RouterModel, RouterPort, RouterState};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "model router smart planner planning plan executor worker lighter cheaper bigger strategy script escalate stuck budget tokens cost zone privacy local cloud models roles run cancel experimental";

pub type RouterPanel = Pg<Router>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    OnOff,
    Farthest,
    Role,
    Cost,
    Zone,
    Use,
    Reset,
    Budget,
    Strategy,
    AddScript,
    RemoveScript,
    Cancel,
    ConfirmScript,
    BackFromReview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Budget,
    Script,
    /// The card that asks before a change.
    Change,
    Strategy,
    RemoveScript,
}

pub struct Router {
    port: Box<dyn RouterPort>,
    sel: usize,
    status: Status,
    /// The change the open card asks about.
    pending: Option<RouterChange>,
    /// A script the person is reading before it is added: (name, text).
    review: Option<(String, String)>,
}

pub fn panel(port: Box<dyn RouterPort>) -> RouterPanel {
    let meta = Meta { id: "modelrouter", aliases: &["router", "models-router"], title: "Model router (experimental)", keywords: KEYWORDS, gate: Gate::ADMIN, port: "RouterPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Router { port, sel: 0, status: None, pending: None, review: None })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("router_status", "Say whether the model router is on, its strategy, budget and farthest place, and the run in progress. Changes nothing.", none, false),
        ToolSpec::new("router_models", "List the models the router knows with their role, cost and place. Changes nothing.", none, false),
        ToolSpec::new("router_set", "Change the router's rules (on or off, a model's role, cost or place, the budget). A hard ask every time, even in Auto mode.", r#"{"type":"object","properties":{"enabled":{"type":"boolean"}}}"#, true),
        ToolSpec::new("router_strategy_add", "Add a strategy script after a trial run. The script is shown in full; a hard ask.", r#"{"type":"object","properties":{"name":{"type":"string"},"source":{"type":"string"}},"required":["name","source"]}"#, true),
        ToolSpec::new("router_cancel", "Cancel the run in progress after the model call that is running.", none, true),
    ]
}

fn next<'a>(cur: &str, all: &[&'a str]) -> &'a str {
    let at = all.iter().position(|a| *a == cur).unwrap_or(all.len() - 1);
    all[(at + 1) % all.len()]
}

const ROLES: [&str; 3] = ["planner", "executor", "both"];
const COSTS: [&str; 4] = ["free", "low", "medium", "high"];
const ZONES: [&str; 3] = ["computer", "network", "internet"];

impl Router {
    fn model(&self, st: &RouterState) -> Option<RouterModel> {
        st.models.get(self.sel).cloned()
    }

    fn ask(&mut self, c: RouterChange, text: String, m: &mut Modals<Kind>) {
        self.pending = Some(c);
        m.ask(Kind::Change, "Change the model router?", &text, "Yes, change it", true);
    }
}

impl Body for Router {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two readings. Every change of the router, a new strategy script and cancelling a run are a hard ask on the page, so the core's own tools of
    /// the same names do those, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "router_status" => {
                let s = self.port.state();
                Ok(format!(
                    "The model router is {}. Strategy: {}. Farthest place: {}. Budget: {} tokens, {} s, {} calls, {} models. Planner: {}. Your strategy scripts: {}. {}{}",
                    if s.enabled { "on" } else { "off" },
                    s.strategy,
                    s.farthest,
                    s.budget[0],
                    s.budget[1],
                    s.budget[2],
                    s.budget[3],
                    s.planner,
                    if s.scripts.is_empty() { "none".to_string() } else { s.scripts.iter().map(|(n, b)| format!("{n} ({b} bytes)")).collect::<Vec<_>>().join(", ") },
                    s.progress.as_deref().map(|p| format!("Run: {p}. ")).unwrap_or_default(),
                    s.last_run
                ))
            }
            "router_models" => {
                let s = self.port.state();
                Ok(if s.models.is_empty() { "The router knows no model.".to_string() } else { s.models.iter().map(|m| format!("{}: {}, cost {}, place {}, {}{}{}", m.id, m.role, m.cost, m.zone, m.abilities, if m.enabled { "" } else { ", switched off" }, if m.too_far { ", too far for the place allowed" } else { "" })).collect::<Vec<_>>().join("\n") })
            }
            "router_set" | "router_strategy_add" | "router_cancel" => Err("This is a hard ask on the page (the person reads the sentence and confirms), so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            'o' => Act::OnOff,
            'm' => Act::Farthest,
            'r' => Act::Role,
            'c' => Act::Cost,
            'z' => Act::Zone,
            'e' => Act::Use,
            'u' => Act::Reset,
            'b' => Act::Budget,
            's' => Act::Strategy,
            'a' => Act::AddScript,
            'x' => Act::RemoveScript,
            'k' => Act::Cancel,
            'y' if self.review.is_some() => Act::ConfirmScript,
            'n' if self.review.is_some() => Act::BackFromReview,
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Model router");
            return self.say(false, "Only an administrator changes the model router.");
        }
        let st = self.port.state();
        let cur = self.model(&st);
        match a {
            Act::Pick(i) => self.sel = i,
            Act::BackFromReview => self.review = None,
            Act::ConfirmScript => {
                if let Some((name, src)) = self.review.take() {
                    self.ask(RouterChange::AddScript(name.clone(), src), format!("Add the strategy script {name}? It is tried on a sample first."), m);
                }
            }
            Act::Cancel => {
                let r = self.port.cancel_run();
                match r {
                    Ok(s) => self.say(true, s),
                    Err(e) => self.say(false, e),
                }
            }
            Act::OnOff => {
                let on = !st.enabled;
                self.ask(RouterChange::Enabled(on), format!("Turn the model router {}?", if on { "on" } else { "off" }), m);
            }
            Act::Farthest => {
                let z = next(&st.farthest, &ZONES).to_string();
                self.ask(RouterChange::Farthest(z.clone()), format!("Let models run on {z} or closer?"), m);
            }
            Act::Role | Act::Cost | Act::Zone | Act::Use | Act::Reset => {
                let Some(mo) = cur else { return self.say(false, "There are no models yet: add a provider in Settings, Models.") };
                let id = mo.id.clone();
                let (c, t) = match a {
                    Act::Role => {
                        let r = next(&mo.role, &ROLES).to_string();
                        (RouterChange::Role(id.clone(), r.clone()), format!("{id}: use it as {r}?"))
                    }
                    Act::Cost => {
                        let r = next(&mo.cost, &COSTS).to_string();
                        (RouterChange::Cost(id.clone(), r.clone()), format!("{id}: count its cost as {r}?"))
                    }
                    Act::Zone => {
                        let r = next(&mo.zone, &ZONES).to_string();
                        (RouterChange::Zone(id.clone(), r.clone()), format!("{id}: it runs on {r}?"))
                    }
                    Act::Use => (RouterChange::ModelEnabled(id.clone(), !mo.enabled), format!("{id}: {} for the router?", if mo.enabled { "stop using it" } else { "use it" })),
                    _ => (RouterChange::ModelReset(id.clone()), format!("{id}: go back to the hints from its provider?")),
                };
                self.ask(c, t, m);
            }
            Act::Budget => {
                let b = st.budget;
                m.open_form(
                    Kind::Budget,
                    ModalForm::new(A_MODAL, "Budget limits of a run")
                        .number("Tokens", &b[0].to_string(), None, None, "all models together")
                        .number("Model calls", &b[1].to_string(), None, None, "all models together")
                        .number("Tries per step", &b[2].to_string(), None, None, "all executors")
                        .number("Rounds with the planner per step", &b[3].to_string(), None, None, "0 to 5"),
                );
            }
            Act::Strategy => {
                let mut rows = vec![("default".to_string(), "default (built in)".to_string(), if st.strategy == "default" { "in use".to_string() } else { String::new() })];
                rows.extend(st.scripts.iter().map(|(n, _)| (n.clone(), n.clone(), if *n == st.strategy { "in use".to_string() } else { String::new() })));
                m.pick(Kind::Strategy, "Which strategy decides?", &rows);
            }
            Act::AddScript => m.open_form(Kind::Script, ModalForm::new(A_MODAL, "Add a strategy script").text("Name", "", "lowercase letters, digits, - and _").required().path("File in your home folder", "", "a JavaScript file that defines decide(input)").required()),
            Act::RemoveScript => {
                if st.scripts.is_empty() {
                    return self.say(false, "There are no scripts of yours to remove.");
                }
                let rows: Vec<(String, String, String)> = st.scripts.iter().map(|(n, b)| (n.clone(), n.clone(), format!("{b} bytes"))).collect();
                m.pick(Kind::RemoveScript, "Remove which script?", &rows);
            }
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes the model router.".into());
        }
        match k {
            Kind::Budget => {
                let mut b = [0u64; 4];
                for (i, what) in ["Tokens", "Model calls", "Tries per step", "Rounds"].iter().enumerate() {
                    b[i] = f.number_of(i).filter(|n| *n >= 0.0 && n.fract() == 0.0).ok_or(format!("{what}: a whole number"))? as u64;
                }
                if b[3] > 5 || b[0] == 0 || b[1] == 0 || b[2] == 0 {
                    return Err("Tokens, calls and tries need at least 1; rounds 0 to 5.".into());
                }
                if self.port.state().budget == b {
                    return Err("Nothing changed.".into());
                }
                self.ask(RouterChange::Budget(b), format!("Limit a run to {} tokens and {} calls, {} tries and {} rounds with the planner per step?", b[0], b[1], b[2], b[3]), m);
                Ok(String::new())
            }
            Kind::Script => {
                let name = f.value(0).trim().to_string();
                let src = self.port.read_script(&name, &f.value(1))?;
                self.review = Some((name, src));
                Ok(String::new())
            }
            _ => Ok(String::new()),
        }
    }

    fn picked(&mut self, k: Kind, id: &str, m: &mut Modals<Kind>) {
        match k {
            Kind::Strategy => self.ask(RouterChange::Strategy(id.to_string()), format!("Use the strategy {id} to decide which model takes each step?"), m),
            Kind::RemoveScript => self.ask(RouterChange::RemoveScript(id.to_string()), format!("Remove the strategy script {id}?"), m),
            _ => {}
        }
    }

    fn no(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::Change {
            self.pending = None;
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k != Kind::Change || !self.port.is_admin() {
            return;
        }
        let Some(c) = self.pending.take() else { return };
        match self.port.apply(&c) {
            Ok(s) => {
                self.port.audit("settings.router", &format!("{c:?}").chars().take(60).collect::<String>());
                self.say(true, s);
            }
            Err(e) => self.say(false, e),
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(format!("Router {} (experimental), strategy {}", if s.enabled { "on" } else { "off" }, s.strategy))
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let st = self.port.state();
        let sts = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &sts);
        if let Some((name, src)) = self.review.clone() {
            y = ink.para(c, 0.0, y, w, &format!("The script {name} ({} bytes). It runs in a sandbox with no file, network or program access, and decides which model sees each step of your work.", src.len()), TypeRole::Body, Tone::Warn, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, &src, TypeRole::Small, Tone::Text, TextStyle::Mono);
            return ink.buttons(c, 0.0, y, w, &[("Add this script".to_string(), acts.reg(Act::ConfirmScript), true), ("Back".to_string(), acts.reg(Act::BackFromReview), false)]);
        }
        self.sel = self.sel.min(st.models.len().saturating_sub(1));
        y = note(c, ink, y, w, "Experimental. A bigger model plans a goal into small steps, lighter models do them, and a stuck one asks the bigger one. Runs start in the chat (router_run), where the plan is shown on the card; this page sets the rules.");
        y = line(c, ink, y, w, "Router", if st.enabled { "on" } else { "off" }, if st.enabled { Tone::Good } else { Tone::Text });
        y = line(c, ink, y, w, "Strategy", &st.strategy, Tone::Text);
        y = line(c, ink, y, w, "Farthest place", &format!("{} or closer", st.farthest), Tone::Text);
        y = line(c, ink, y, w, "Budget of a run", &format!("{} tokens, {} calls; {} tries and {} planner rounds per step", st.budget[0], st.budget[1], st.budget[2], st.budget[3]), Tone::Text);
        y = line(c, ink, y, w, "Planner", &st.planner, Tone::Text);
        match &st.progress {
            Some(p) => {
                y = ink.para(c, 0.0, y, w, "A run is going on. Cancel run stops it after the model call that is running.", TypeRole::Body, Tone::Warn, TextStyle::Bold);
                y = ink.para(c, 0.0, y, w, p, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
            None => y = line(c, ink, y, w, "The latest run", &st.last_run, Tone::Muted),
        }
        let mut b = vec![("Router on or off".to_string(), acts.reg(Act::OnOff), true), ("Farthest place".to_string(), acts.reg(Act::Farthest), false), ("Budget".to_string(), acts.reg(Act::Budget), false), ("Strategy".to_string(), acts.reg(Act::Strategy), false), ("Add a script".to_string(), acts.reg(Act::AddScript), false)];
        if !st.scripts.is_empty() {
            b.push(("Remove a script".to_string(), acts.reg(Act::RemoveScript), false));
        }
        if st.progress.is_some() {
            b.push(("Cancel the run".to_string(), acts.reg(Act::Cancel), false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        y = line(c, ink, y, w, "Models", &if st.models.is_empty() { "none yet: add a provider in Settings, Models".to_string() } else { String::new() }, Tone::Text);
        for (i, mo) in st.models.iter().enumerate() {
            let chip = if !mo.enabled { "off" } else if mo.too_far { "too far" } else { "usable" };
            let id = acts.reg(Act::Pick(i));
            y = ink.tap(c, 0.0, y, w, &format!("{}  {}, cost {}, {}, {}  [{chip}]", mo.id, mo.role, mo.cost, mo.zone, mo.abilities), if mo.too_far { Tone::Warn } else { Tone::Text }, id, Some(i == self.sel));
        }
        if !st.models.is_empty() {
            y = ink.buttons(c, 0.0, y, w, &[("Role".to_string(), acts.reg(Act::Role), false), ("Cost".to_string(), acts.reg(Act::Cost), false), ("Where it runs".to_string(), acts.reg(Act::Zone), false), ("Use or not".to_string(), acts.reg(Act::Use), false), ("Back to the hints".to_string(), acts.reg(Act::Reset), false)]);
        }
        let mut lines = vec![format!("default (built in): the cheapest model that can do the step; asks the planner on a block or the second failure{}", if st.strategy == "default" { "  [in use]" } else { "" })];
        lines.extend(st.scripts.iter().map(|(n, b)| format!("{n} (your script, {b} bytes){}", if st.strategy == *n { "  [in use]" } else { "" })));
        for l in lines {
            y = note(c, ink, y, w, &l);
        }
        y
    }
}
