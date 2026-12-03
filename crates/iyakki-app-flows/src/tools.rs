//! The chat tools of the FLOWS app beside the three step tools of the run page (rows F-SDK-1161, F-SDK-1160): everything the home screen, the history, the
//! templates, the webhooks and the graph of the editor can do has a tool, and each tool calls the port function its button calls. A tool that only reads is
//! free; a tool that changes anything asks (the card of the tool takes the place of the screen's question). The port's own refusal is the answer in words.
//! The agent's own flow tools (`flow_get`, `flow_edit`, `flow_publish` and the rest, in the agent crate) stay what they are; these are the screen's switches.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::flows::{EditEdge, MAX_EXPORT};
use iyakki_ui_sdk::graph::{GEdge, GNode, Graph};
use iyakki_ui_sdk::toolargs::Args;

use crate::{cut, FlowsApp};

/// The most characters of an exported text one tool answer carries.
const ANSWER_CHARS: usize = 6000;

pub(crate) fn tool_specs() -> Vec<ToolSpec> {
    let flow = r#"{"type":"object","properties":{"flow":{"type":"string","description":"the flow's id"}},"required":["flow"]}"#;
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("flows_history", "List the published versions of a flow, newest first, with who published each and which one runs now", flow, false),
        ToolSpec::new("flows_rollback", "Go back to an old version of a flow: it becomes the draft and is published again as the next version", r#"{"type":"object","properties":{"flow":{"type":"string"},"version":{"type":"integer"}},"required":["flow","version"]}"#, true),
        ToolSpec::new("flows_export", "Give the exported text of a flow (never a secret)", flow, false),
        ToolSpec::new("flows_import", "Make a new draft flow from exported text", r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#, true),
        ToolSpec::new("flows_templates", "List the templates a flow can be made from, with what each needs", none, false),
        ToolSpec::new("flows_from_template", "Make a draft flow from a template (its schedule stays off)", r#"{"type":"object","properties":{"template":{"type":"string"},"name":{"type":"string"}},"required":["template"]}"#, true),
        ToolSpec::new("flows_new", "Make an empty draft flow with one step", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, true),
        ToolSpec::new("flows_delete", "Delete a flow with all its versions and its runs (this cannot be undone)", flow, true),
        ToolSpec::new("flows_hooks", "List the webhooks of the account, with whether each is on", none, false),
        ToolSpec::new("flows_hook_set", "Turn a webhook on or off (on lets a program outside start the flow)", r#"{"type":"object","properties":{"hook":{"type":"string"},"on":{"type":"boolean"}},"required":["hook","on"]}"#, true),
        // F-SDK-3022, F-SDK-3023, F-SDK-3025, F-SDK-7601: the new pages. A webhook's secret has no tool: it is shown on the screen once and never to the assistant.
        ToolSpec::new("flows_settings", "List the account settings of FLOWS (the assistant's switch and limit, the outside-message policy) with their values", none, false),
        ToolSpec::new("flows_setting_set", "Change one account setting of FLOWS by one step: up switches it on or raises it, down switches it off or lowers it", r#"{"type":"object","properties":{"id":{"type":"string"},"up":{"type":"boolean"}},"required":["id","up"]}"#, true),
        ToolSpec::new("flows_node_updates", "List the steps of a flow whose kind has a newer version, with how many runs each touches", flow, false),
        ToolSpec::new("flows_node_update_apply", "Apply the update of one step of a flow, or of every step whose update is compatible when no step is given", r#"{"type":"object","properties":{"flow":{"type":"string"},"step":{"type":"string"}},"required":["flow"]}"#, true),
        ToolSpec::new("flows_next_runs", "List the runs the schedules will start next, soonest first", none, false),
        ToolSpec::new("flows_qa_report", "Give the QA report of a run as lines", r#"{"type":"object","properties":{"run":{"type":"string"}},"required":["run"]}"#, false),
        ToolSpec::new("flows_draft_view", "Show a flow's draft as its steps and arrows", flow, false),
        ToolSpec::new("flows_draft_connect", "Join two steps of a flow's draft by an arrow (what the graph's Connect does)", r#"{"type":"object","properties":{"flow":{"type":"string"},"from":{"type":"string"},"to":{"type":"string"},"when":{"type":"string"}},"required":["flow","from","to"]}"#, true),
        ToolSpec::new("flows_draft_unlink", "Take the arrow between two steps of a flow's draft away (what the graph's Unlink does)", r#"{"type":"object","properties":{"flow":{"type":"string"},"from":{"type":"string"},"to":{"type":"string"}},"required":["flow","from","to"]}"#, true),
        ToolSpec::new("flows_draft_tidy", "Put the boxes of a flow's draft in a tidy layout, one row for each layer (what the graph's Tidy does)", flow, true),
    ]
}

fn need(args: &Args, key: &str, what: &str) -> Result<String, String> {
    args.str(key).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| format!("{what} is needed"))
}

impl FlowsApp {
    /// The editor holds changes that are not saved for this flow: a tool must not write the draft behind its back.
    fn guard_editor(&self, flow: &str) -> Result<(), String> {
        match &self.editor {
            Some(e) if e.draft().id == flow && e.dirty() => Err("The editor has changes that are not saved for this flow: save them or leave the editor first.".into()),
            _ => Ok(()),
        }
    }

    /// The editor shows the draft the tool just wrote.
    fn reopen_editor(&mut self, flow: &str) {
        if matches!(self.editor.as_ref(), Some(e) if e.draft().id == flow) {
            if let Ok(e) = crate::editor::Editor::open(&mut *self.port, flow) {
                self.editor = Some(e);
            }
        }
    }

    fn graph_of(&mut self, flow: &str) -> Result<(iyakki_ui_sdk::flows::FlowDraft, Graph), String> {
        let d = self.port.draft(flow).map_err(|e| e.sentence().to_string())?;
        let mut g = Graph::default();
        g.set(d.steps.iter().map(|s| GNode::new(&s.id, s.title(), &s.kind, s.x, s.y)).collect(), d.edges.iter().map(|e| GEdge::new(&e.from, &e.to)).collect()).map_err(|e| e.to_string())?;
        Ok((d, g))
    }

    /// Run one of the tools of this file; the answer is a sentence or a few lines.
    pub(crate) fn run_flow_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let sentence = |e: iyakki_ui_sdk::flows::FlowsError| e.sentence().to_string();
        match tool {
            "flows_history" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let v = self.port.history(&flow).map_err(sentence)?;
                if v.is_empty() {
                    return Ok("This flow has no published version yet.".into());
                }
                Ok(v.iter().map(|v| format!("Version {}{}: {} {}{}", v.version, if v.current { " (running now)" } else { "" }, v.by, v.when, if v.summary.is_empty() { String::new() } else { format!(" - {}", v.summary) })).collect::<Vec<_>>().join("\n"))
            }
            "flows_rollback" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let to = args.uint("version").filter(|n| *n > 0).ok_or("the version number is needed")? as u32;
                self.guard_editor(&flow)?;
                let n = self.port.rollback(&flow, to).map_err(sentence)?;
                self.reopen_editor(&flow);
                Ok(format!("Version {to} of {flow} is published again as version {n}."))
            }
            "flows_export" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let t = self.port.export(&flow).map_err(sentence)?;
                if t.chars().count() > ANSWER_CHARS {
                    return Ok(format!("{}\n... the text goes on ({} characters in all, the limit of one answer is {ANSWER_CHARS}).", cut(&t, ANSWER_CHARS), t.chars().count()));
                }
                Ok(t)
            }
            "flows_import" => {
                let text = args.str("text").unwrap_or("").to_string();
                if text.trim().is_empty() {
                    return Err("the text of the flow is needed".into());
                }
                if text.chars().count() > MAX_EXPORT {
                    return Err("that text is too long to be a flow".into());
                }
                let id = self.port.import(&text).map_err(sentence)?;
                self.read_lists();
                Ok(format!("Imported as {id}. It is a draft."))
            }
            "flows_templates" => {
                let t = self.port.templates().map_err(sentence)?;
                if t.is_empty() {
                    return Ok("There are no templates.".into());
                }
                Ok(t.iter().map(|t| format!("{}: {} - {}{}", t.id, t.name, t.summary, if t.needs.is_empty() { String::new() } else { format!(" (needs {})", t.needs.join(", ")) })).collect::<Vec<_>>().join("\n"))
            }
            "flows_from_template" => {
                let t = need(&args, "template", "the template's id")?;
                let id = self.port.from_template(&t, args.str("name").unwrap_or("")).map_err(sentence)?;
                self.read_lists();
                Ok(format!("Made {id} from the template. Its schedule is off until the person turns it on."))
            }
            "flows_new" => {
                let name = need(&args, "name", "the flow's name")?;
                let id = self.port.new_flow(&name).map_err(sentence)?;
                self.read_lists();
                Ok(format!("Made {id}. It is a draft."))
            }
            "flows_delete" => {
                let flow = need(&args, "flow", "the flow's id")?;
                self.guard_editor(&flow)?;
                self.port.delete_flow(&flow).map_err(sentence)?;
                if matches!(self.editor.as_ref(), Some(e) if e.draft().id == flow) {
                    self.leave_edit();
                }
                self.read_lists();
                Ok(format!("Deleted {flow}."))
            }
            "flows_hooks" => {
                let h = self.port.hooks(None).map_err(sentence)?;
                if h.is_empty() {
                    return Ok("No flow has a webhook.".into());
                }
                Ok(h.iter().map(|h| format!("{}: {} is {}{}{}", h.id, h.flow_name, if h.enabled { "on" } else { "off" }, if h.published { "" } else { " (not in a published version)" }, if h.last.is_empty() { String::new() } else { format!(", {}", h.last) })).collect::<Vec<_>>().join("\n"))
            }
            "flows_hook_set" => {
                let hook = need(&args, "hook", "the webhook's id")?;
                let on = args.bool("on").ok_or("say whether the webhook is on or off")?;
                self.port.set_hook(&hook, on).map_err(sentence)?;
                Ok(format!("The webhook {hook} is {}.", if on { "on" } else { "off" }))
            }
            "flows_settings" => {
                let v = self.port.settings().map_err(sentence)?;
                if v.is_empty() {
                    return Ok("There are no settings here.".into());
                }
                Ok(v.iter().map(|r| format!("{}: {} = {}", r.id, r.label, r.value)).collect::<Vec<_>>().join("\n"))
            }
            "flows_setting_set" => {
                let id = need(&args, "id", "the setting's id")?;
                let up = args.bool("up").ok_or("say whether to raise (up) or lower (down) it")?;
                self.port.change_setting(&id, up).map_err(sentence)?;
                let now = self.port.settings().ok().and_then(|v| v.into_iter().find(|r| r.id == id)).map(|r| r.value).unwrap_or_default();
                Ok(format!("{id} is now {now}."))
            }
            "flows_node_updates" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let v = self.port.node_updates(&flow).map_err(sentence)?;
                if v.is_empty() {
                    return Ok("Every step is up to date.".into());
                }
                Ok(v.iter().map(|u| format!("{}: {} ({}) to version {} - {}", u.step, u.title, u.kind, u.to_version, if u.compatible { format!("{} waiting, {} going", u.waiting, u.going) } else { "needs the person's look".to_string() })).collect::<Vec<_>>().join("\n"))
            }
            "flows_node_update_apply" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let step = args.str("step").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
                self.port.apply_node_update(&flow, step.as_deref()).map_err(sentence)
            }
            "flows_next_runs" => {
                let v = self.port.next_runs().map_err(sentence)?;
                if v.is_empty() {
                    return Ok("No schedule will start a run.".into());
                }
                Ok(v.iter().map(|n| format!("{} - {} - {}", n.flow_name, n.trigger, n.when)).collect::<Vec<_>>().join("\n"))
            }
            "flows_qa_report" => {
                let run = need(&args, "run", "the run's id")?;
                Ok(cut(&self.port.qa_report(&run).map_err(sentence)?.join("\n"), ANSWER_CHARS))
            }
            "flows_draft_view" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let d = self.port.draft(&flow).map_err(sentence)?;
                let mut out = vec![format!("{} (version {}, {} steps, {} arrows)", d.name, d.version, d.steps.len(), d.edges.len())];
                out.extend(d.steps.iter().map(|s| format!("step {}: {} ({})", s.id, s.title(), s.kind)));
                out.extend(d.edges.iter().map(|e| format!("arrow {} -> {}{}", e.from, e.to, if e.when.is_empty() { String::new() } else { format!(" when {}", e.when) })));
                Ok(out.join("\n"))
            }
            "flows_draft_connect" | "flows_draft_unlink" => {
                let flow = need(&args, "flow", "the flow's id")?;
                let (from, to) = (need(&args, "from", "the step the arrow leaves")?, need(&args, "to", "the step the arrow reaches")?);
                self.guard_editor(&flow)?;
                let (mut d, g) = self.graph_of(&flow)?;
                if tool == "flows_draft_connect" {
                    g.check_edge(&from, &to)?;
                    let mut e = EditEdge::new(&from, &to);
                    e.when = args.str("when").unwrap_or("").trim().to_string();
                    d.edges.push(e);
                } else {
                    let before = d.edges.len();
                    d.edges.retain(|e| !(e.from == from && e.to == to));
                    if d.edges.len() == before {
                        return Err(format!("There is no arrow from {from} to {to}."));
                    }
                }
                d.graph_edited = true;
                self.port.save_draft(&d).map_err(sentence)?;
                self.reopen_editor(&flow);
                Ok(if tool == "flows_draft_connect" { format!("{from} now leads to {to}. The draft is saved, not published.") } else { format!("The arrow from {from} to {to} is gone. The draft is saved, not published.") })
            }
            "flows_draft_tidy" => {
                let flow = need(&args, "flow", "the flow's id")?;
                self.guard_editor(&flow)?;
                let (mut d, g) = self.graph_of(&flow)?;
                for (id, x, y) in g.tidy() {
                    if let Some(s) = d.steps.iter_mut().find(|s| s.id == id) {
                        s.x = x;
                        s.y = y;
                    }
                }
                self.port.save_draft(&d).map_err(sentence)?;
                self.reopen_editor(&flow);
                Ok("The boxes are in a tidy layout. The draft is saved, not published.".into())
            }
            _ => Err(format!("this app has no tool `{tool}`")),
        }
    }
}
