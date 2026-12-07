//! The chat tools of DASH (row F-SDK-1243): free reads of the boards, the open board's panels, one panel's numbers and the data sources, free steps that
//! only move the screen (open a board, enlarge a panel), and asking tools for what runs queries or changes the time range of the board (the port reloads the
//! panels). Each tool calls the function the screen's control calls. A panel's numbers are read from the port's own answer; a panel that failed says the
//! data source's sentence, never a credential.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::dash::{Body, Cell, SourceDraft, SourceFieldKind, PanelSpec, PanelState, PanelView, ShareRow, SourceRepair, SourceState, MAX_PANELS, RANGES, REFRESH};
use iyakki_ui_sdk::toolargs::Args;

use super::edit::{parse_steps, parse_unit, parse_visual};
use super::{DashApp, Page};

/// The most table rows or bars one tool answer lists; the answer says how many more there are.
const MOST_ROWS: usize = 50;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let id = "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}";
    vec![
        ToolSpec::new("dash_boards", "List the person's dashboards (id, title, panels, shared with them)", none, false),
        ToolSpec::new("dash_open", "Open a dashboard on the screen and say its panels (id of the board)", id, false),
        ToolSpec::new("dash_panels", "List the panels of the open dashboard with their state and time range", none, false),
        ToolSpec::new("dash_panel", "Read the numbers of one panel of the open dashboard (id of the panel): the series' last, lowest and highest value, the bars, the value or the table", id, false),
        ToolSpec::new("dash_enlarge", "Enlarge a panel of the open dashboard on the screen (id of the panel)", id, false),
        ToolSpec::new("dash_sources", "List the data sources and how each stands", none, false),
        ToolSpec::new("dash_set_range", "Change the time range of the open dashboard: 5m, 15m, 1h, 6h, 24h, 7d, 30d or 90d (the panels load again)", "{\"type\":\"object\",\"properties\":{\"range\":{\"type\":\"string\"}},\"required\":[\"range\"]}", true),
        ToolSpec::new("dash_refresh", "Run every panel of the open dashboard again (this asks the data sources)", none, true),
    ]
    .into_iter()
    .chain(edit_specs())
    .collect()
}

/// The tools of the editing side (F-SDK-1241) and of the rest of the old screen (F-SDK-1242): each calls the function its button calls.
fn edit_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let board = "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\",\"description\":\"the dashboard's id\"}},\"required\":[\"board\"]}";
    let panel = "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"panel\":{\"type\":\"string\"}},\"required\":[\"board\",\"panel\"]}";
    vec![
        ToolSpec::new("dash_spec", "Show a dashboard as the editor holds it: its panels with kind, data source, query text, place and size, and its variables", board, false),
        ToolSpec::new("dash_new", "Make an empty dashboard with this title", "{\"type\":\"object\",\"properties\":{\"title\":{\"type\":\"string\"}},\"required\":[\"title\"]}", true),
        ToolSpec::new("dash_delete", "Delete a dashboard of the person's own with its panels (this cannot be undone)", board, true),
        ToolSpec::new("dash_templates", "List the templates a dashboard can be made from and the kind of data source each needs", none, false),
        ToolSpec::new("dash_from_template", "Make a dashboard from a template and one of the person's data sources of the kind it needs", "{\"type\":\"object\",\"properties\":{\"template\":{\"type\":\"string\"},\"source\":{\"type\":\"string\"},\"title\":{\"type\":\"string\"}},\"required\":[\"template\",\"source\"]}", true),
        ToolSpec::new("dash_export", "Give the exported text of a dashboard (never a secret)", board, false),
        ToolSpec::new("dash_import", "Make a dashboard from exported text", "{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}", true),
        ToolSpec::new("dash_panel_csv", "Give the numbers of one panel of the open dashboard as CSV text", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", false),
        ToolSpec::new("dash_test_source", "Try a data source now and say how it stands (this contacts it)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        // F-SDK-3033 (2026-12-02): changes a source's address, so it asks. To remove: delete this line, the arm below and its test.
        ToolSpec::new("dash_use_cluster_address", "Change a data source that points at this computer to the address its service has in the cluster (only when the cluster has one; it changes the source's address and keeps the rest)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        // F-SDK-3032 (2026-12-02): the kinds of data source and how a source is added or changed. To remove: delete these two lines, their arms below and their test.
        ToolSpec::new("dash_source_kinds", "List the kinds of data source that can be added and the fields each one takes (a sign-in field takes a vault reference, never the secret)", none, false),
        ToolSpec::new("dash_source_save", "Add a data source (no id) or change one (id): kind, name, values {field: text} and secrets {field: vault reference such as uvault:name}; never put the secret itself", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"values\":{\"type\":\"object\"},\"secrets\":{\"type\":\"object\"}},\"required\":[\"kind\",\"name\"]}", true),
        // F-SDK-7497 (2026-12-02): takes a data source away, so it asks. To remove: delete this line, the arm below and its test.
        ToolSpec::new("dash_remove_source", "Remove a data source whose service is not installed on this computer (only when the plan for it says so; panels that use it show an error afterwards)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("dash_shares", "Say who a dashboard of the person's own is shared with", board, false),
        ToolSpec::new("dash_share_set", "Share a dashboard with these accounts and no others: names separated by commas, a + after a name lets it run the panels again (an empty list stops sharing)", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"accounts\":{\"type\":\"string\"}},\"required\":[\"board\",\"accounts\"]}", true),
        ToolSpec::new("dash_zoom", "Show a window of time of the open dashboard, in milliseconds since the epoch (the panels load again)", "{\"type\":\"object\",\"properties\":{\"from_ms\":{\"type\":\"integer\"},\"to_ms\":{\"type\":\"integer\"}},\"required\":[\"from_ms\",\"to_ms\"]}", true),
        ToolSpec::new("dash_reset_window", "Go back from a zoomed window to the time range of the tabs (the panels load again)", none, true),
        ToolSpec::new("dash_board_set", "Change a dashboard's title, description or refresh period (0, 5, 10, 30, 60 or 300 seconds)", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"title\":{\"type\":\"string\"},\"description\":{\"type\":\"string\"},\"refresh_s\":{\"type\":\"integer\"}},\"required\":[\"board\"]}", true),
        ToolSpec::new("dash_panel_add", "Add a panel to a dashboard: kind (line, area, bars, stacked bars, pie, donut, heatmap, stat, gauge, table, text), title, query, optional data source, unit, smallest and largest value, thresholds like 80:amber,95:red, and the words of a text panel", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"title\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"query\":{\"type\":\"string\"},\"source\":{\"type\":\"string\"},\"unit\":{\"type\":\"string\"},\"min\":{\"type\":\"number\"},\"max\":{\"type\":\"number\"},\"thresholds\":{\"type\":\"string\"},\"text\":{\"type\":\"string\"}},\"required\":[\"board\",\"title\",\"kind\"]}", true),
        ToolSpec::new("dash_panel_set", "Change what a panel shows: any of title, kind, query, source, unit, min, max, thresholds and text", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"panel\":{\"type\":\"string\"},\"title\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"query\":{\"type\":\"string\"},\"source\":{\"type\":\"string\"},\"unit\":{\"type\":\"string\"},\"min\":{\"type\":\"number\"},\"max\":{\"type\":\"number\"},\"thresholds\":{\"type\":\"string\"},\"text\":{\"type\":\"string\"}},\"required\":[\"board\",\"panel\"]}", true),
        ToolSpec::new("dash_panel_place", "Move and resize a panel on the 24-column grid: any of x, y, w, h (it may not cover another panel)", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"panel\":{\"type\":\"string\"},\"x\":{\"type\":\"integer\"},\"y\":{\"type\":\"integer\"},\"w\":{\"type\":\"integer\"},\"h\":{\"type\":\"integer\"}},\"required\":[\"board\",\"panel\"]}", true),
        ToolSpec::new("dash_panel_duplicate", "Copy a panel below the others", panel, true),
        ToolSpec::new("dash_panel_remove", "Remove a panel from a dashboard", panel, true),
        ToolSpec::new("dash_var_set", "Add or change a variable of a dashboard: kind choices, steps or query, with options separated by commas (or the query and its data source)", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"options\":{\"type\":\"string\"},\"query\":{\"type\":\"string\"},\"source\":{\"type\":\"string\"}},\"required\":[\"board\",\"name\",\"kind\"]}", true),
        // F-SDK-9300: keeps the person's time zone for the account (asks); an empty zone goes back to the machine's.
        ToolSpec::new("dash_set_zone", "Keep a time zone for this account so the boards' time axis follows it, such as Europe/Paris or Asia/Kolkata (an empty zone goes back to this machine's zone)", "{\"type\":\"object\",\"properties\":{\"zone\":{\"type\":\"string\"}},\"required\":[\"zone\"]}", true),
        ToolSpec::new("dash_var_remove", "Remove a variable of a dashboard", "{\"type\":\"object\",\"properties\":{\"board\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"board\",\"name\"]}", true),
    ]
}

fn state_word(s: &PanelState) -> String {
    match s {
        PanelState::Loading => "loading".into(),
        PanelState::Failed(why) => format!("failed: {why}"),
        PanelState::Ready => "ready".into(),
    }
}

fn numbers(p: &PanelView) -> String {
    let u = p.unit;
    let mut out = match &p.body {
        Body::Lines(lines) => {
            if lines.is_empty() {
                "No series.".to_string()
            } else {
                lines
                    .iter()
                    .map(|l| {
                        if l.points.is_empty() {
                            return format!("{}: no points", l.name);
                        }
                        let vals = l.points.iter().map(|p| p.1);
                        let lo = vals.clone().fold(f64::INFINITY, f64::min);
                        let hi = vals.fold(f64::NEG_INFINITY, f64::max);
                        let last = l.points.last().map(|p| p.1).unwrap_or(0.0);
                        format!("{}: last {}, lowest {}, highest {} ({} points)", l.name, u.format(last), u.format(lo), u.format(hi), l.points.len())
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        Body::Bars(bars) => {
            let mut v: Vec<String> = bars.iter().take(MOST_ROWS).map(|(n, x)| format!("{n}: {}", u.format(*x))).collect();
            if bars.len() > MOST_ROWS {
                v.push(format!("and {} more", bars.len() - MOST_ROWS));
            }
            if v.is_empty() {
                "No bars.".to_string()
            } else {
                v.join("\n")
            }
        }
        Body::Stat { value, caption } => format!("{} {caption}", u.format(*value)).trim().to_string(),
        Body::Gauge { value, min, max } => format!("{} (from {} to {})", u.format(*value), u.format(*min), u.format(*max)),
        Body::Table { columns, rows } => {
            let mut v = vec![columns.join(" | ")];
            v.extend(rows.iter().take(MOST_ROWS).map(|r| r.join(" | ")));
            if rows.len() > MOST_ROWS {
                v.push(format!("and {} more rows", rows.len() - MOST_ROWS));
            }
            v.join("\n")
        }
        Body::Text(t) => t.clone(),
        Body::Empty => "The panel has no data.".to_string(),
    };
    for n in &p.notes {
        out.push_str(&format!("\nNote: {n}"));
    }
    out
}

#[cfg(test)]
pub(crate) fn numbers_for_test(p: &PanelView) -> String {
    numbers(p)
}

impl DashApp {
    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's control uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let id = args.str("id").unwrap_or("").to_string();
        self.status = None;
        let said = |a: &DashApp| match &a.status {
            Some((t, false)) => Err(t.clone()),
            _ => Ok(()),
        };
        match tool {
            "dash_boards" => {
                self.reload_boards();
                said(self)?;
                if self.boards.is_empty() {
                    return Ok("There are no dashboards.".into());
                }
                Ok(self.boards.iter().map(|b| format!("{}: {} ({} panels{})", b.id, b.title, b.panels, if b.shared { ", shared with you" } else { "" })).collect::<Vec<_>>().join("\n"))
            }
            "dash_open" => {
                self.open(&id);
                said(self)?;
                self.run_tool("dash_panels", "{}")
            }
            "dash_panels" => {
                if matches!(self.page, Page::Board | Page::Panel) {
                    self.board = self.port.board().or(self.board.take());
                }
                let b = self.board.as_ref().ok_or("No dashboard is open. Open one with dash_open.")?;
                let mut out = vec![format!("{} (time range {}){}", b.title, b.range, if b.description.is_empty() { String::new() } else { format!(": {}", b.description) })];
                if b.panels.is_empty() {
                    out.push("The board has no panels.".into());
                }
                out.extend(b.panels.iter().map(|p| format!("{}: {} ({}) {}", p.id, p.title, p.visual.label(), state_word(&p.state))));
                Ok(out.join("\n"))
            }
            "dash_panel" | "dash_enlarge" => {
                if matches!(self.page, Page::Board | Page::Panel) {
                    self.board = self.port.board().or(self.board.take());
                }
                let b = self.board.as_ref().ok_or("No dashboard is open. Open one with dash_open.")?;
                let at = b.panels.iter().position(|p| p.id == id).ok_or("The open dashboard has no panel with that id.")?;
                let p = b.panels[at].clone();
                if tool == "dash_enlarge" {
                    self.page = Page::Board;
                    self.open_panel(at);
                    return Ok(format!("{} is enlarged.", p.title));
                }
                match &p.state {
                    PanelState::Loading => Err(format!("{} is still loading; ask again in a moment.", p.title)),
                    PanelState::Failed(why) => Err(format!("{} failed: {why}", p.title)),
                    PanelState::Ready => Ok(format!("{}\n{}", p.title, numbers(&p))),
                }
            }
            "dash_sources" => {
                self.reload_sources();
                said(self)?;
                if self.sources.is_empty() {
                    return Ok("There are no data sources.".into());
                }
                Ok(self
                    .sources
                    .iter()
                    .map(|s| {
                        let st = match &s.state {
                            SourceState::Ok => "working".to_string(),
                            SourceState::Failed(w) => format!("failed: {w}"),
                            SourceState::Unknown => "not tried yet".to_string(),
                        };
                        format!("{}: {} ({}) {st}{}", s.id, s.name, s.kind, if s.shared { ", shared" } else { "" })
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "dash_set_range" => {
                let r = args.str("range").unwrap_or("").trim().to_string();
                if !RANGES.contains(&r.as_str()) {
                    return Err(format!("The time range is one of {}.", RANGES.join(", ")));
                }
                if self.board.is_none() {
                    return Err("No dashboard is open. Open one with dash_open.".into());
                }
                self.port.set_range(&r).map_err(|e| e.sentence())?;
                self.board = self.port.board();
                self.sync_range();
                Ok(format!("The time range is {r}; the panels load again."))
            }
            "dash_refresh" => {
                if self.board.is_none() {
                    return Err("No dashboard is open. Open one with dash_open.".into());
                }
                self.port.refresh();
                self.board = self.port.board();
                Ok("Running every panel again.".into())
            }
            _ => self.run_edit_tool(tool, &args),
        }
    }

    /// The editor must not be written behind its back: this board has changes in the editor that are not saved.
    fn guard_editor(&self, board: &str) -> Result<(), String> {
        match &self.editor {
            Some(e) if e.spec().id == board && e.dirty() => Err("The editor has changes that are not saved for this dashboard: save them or leave the editor first.".into()),
            _ => Ok(()),
        }
    }

    fn reopen_editor(&mut self, board: &str) {
        if matches!(self.editor.as_ref(), Some(e) if e.spec().id == board) {
            if let Ok(e) = super::edit::Editor::open(&mut *self.port, board) {
                self.editor = Some(e);
            }
        }
    }

    /// Read a board's spec, change it with `f`, write it back; the answer says what was done.
    fn change_spec(&mut self, board: &str, f: impl FnOnce(&mut iyakki_ui_sdk::dash::BoardSpec) -> Result<String, String>) -> Result<String, String> {
        self.guard_editor(board)?;
        let mut spec = self.port.spec(board).map_err(|e| e.sentence())?;
        let said = f(&mut spec)?;
        self.port.save(&spec).map_err(|e| e.sentence())?;
        self.reopen_editor(board);
        self.reload_boards();
        Ok(format!("{said} The dashboard is saved."))
    }

    fn run_edit_tool(&mut self, tool: &str, args: &Args) -> Result<String, String> {
        let text = |k: &str| args.str(k).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let need = |k: &str, what: &str| text(k).ok_or_else(|| format!("{what} is needed"));
        let sentence = |e: iyakki_ui_sdk::dash::DashError| e.sentence();
        match tool {
            "dash_spec" => {
                let id = need("board", "the dashboard's id")?;
                let b = self.port.spec(&id).map_err(sentence)?;
                let mut out = vec![format!("{} (refresh {}, {} panels, {} variables){}", b.title, if b.refresh_s == 0 { "never".to_string() } else { format!("every {} s", b.refresh_s) }, b.panels.len(), b.variables.len(), if b.description.is_empty() { String::new() } else { format!(": {}", b.description) })];
                out.extend(b.panels.iter().map(|p| format!("panel {}: {} ({}) at column {} row {}, {} wide {} high, source {}, query {}", p.id, p.title, p.visual.label(), p.cell.x + 1, p.cell.y + 1, p.cell.w, p.cell.h, if p.source.is_empty() { "the dashboard's own" } else { &p.source }, if p.query.is_empty() { "-" } else { &p.query })));
                out.extend(b.variables.iter().map(|v| format!("variable ${}", v.name)));
                Ok(out.join("\n"))
            }
            "dash_new" => {
                let t = need("title", "the title")?;
                let id = self.port.create(&t, None).map_err(sentence)?;
                self.reload_boards();
                Ok(format!("Made the dashboard {id}."))
            }
            "dash_delete" => {
                let id = need("board", "the dashboard's id")?;
                self.guard_editor(&id)?;
                self.port.delete(&id).map_err(sentence)?;
                if matches!(self.editor.as_ref(), Some(e) if e.spec().id == id) {
                    self.leave_edit();
                }
                if self.board.as_ref().is_some_and(|b| b.id == id) {
                    self.board = None;
                    self.page = Page::Boards;
                }
                self.reload_boards();
                Ok(format!("Deleted {id}."))
            }
            "dash_templates" => {
                let t = self.port.templates().map_err(sentence)?;
                if t.is_empty() {
                    return Ok("There are no templates.".into());
                }
                Ok(t.iter().map(|t| format!("{}: {} (needs a data source of the kind {}) - {}", t.id, t.title, t.kind, t.about)).collect::<Vec<_>>().join("\n"))
            }
            "dash_from_template" => {
                let (t, src) = (need("template", "the template's id")?, need("source", "the data source's id")?);
                let id = self.port.create(&text("title").unwrap_or_default(), Some((&t, &src))).map_err(sentence)?;
                self.reload_boards();
                Ok(format!("Made the dashboard {id} from the template."))
            }
            "dash_export" => {
                let id = need("board", "the dashboard's id")?;
                let t = self.port.export(&id).map_err(sentence)?;
                Ok(if t.chars().count() > ANSWER_CHARS { format!("{}\n... the text goes on ({} characters in all).", t.chars().take(ANSWER_CHARS).collect::<String>(), t.chars().count()) } else { t })
            }
            "dash_import" => {
                let t = args.str("text").unwrap_or("").to_string();
                if t.trim().is_empty() {
                    return Err("the text of the dashboard is needed".into());
                }
                let id = self.port.import(&t).map_err(sentence)?;
                self.reload_boards();
                Ok(format!("Imported as {id}."))
            }
            "dash_panel_csv" => {
                let id = need("id", "the panel's id")?;
                if self.board.is_none() {
                    return Err("No dashboard is open. Open one with dash_open.".into());
                }
                let t = self.port.panel_csv(&id).map_err(sentence)?;
                Ok(if t.chars().count() > ANSWER_CHARS { format!("{}\n... the text goes on ({} characters in all).", t.chars().take(ANSWER_CHARS).collect::<String>(), t.chars().count()) } else { t })
            }
            "dash_test_source" => {
                let id = need("id", "the data source's id")?;
                let st = self.port.test_source(&id).map_err(sentence)?;
                self.reload_sources();
                Ok(match st {
                    SourceState::Ok => format!("{id} answered."),
                    SourceState::Failed(w) => format!("{id} did not answer: {w}"),
                    SourceState::Unknown => format!("{id} was not tried (this machine cannot test it)."),
                })
            }
            "dash_use_cluster_address" => {
                let id = need("id", "the data source's id")?;
                let from = match self.port.repair_plan(&id).map_err(sentence)? {
                    SourceRepair::UseCluster { from, .. } => from,
                    SourceRepair::NotInstalled { .. } | SourceRepair::NoCluster(_) | SourceRepair::None => return Err(format!("There is nothing to change for {id}: it does not point at this computer, or the cluster has no service for it.")),
                };
                let to = self.port.use_cluster_address(&id).map_err(sentence)?;
                self.reload_sources();
                Ok(format!("{id} now uses {to} instead of {from}. Try it with dash_test_source."))
            }
            "dash_source_kinds" => {
                let kinds = self.port.source_kinds().map_err(sentence)?;
                if kinds.is_empty() {
                    return Ok("No kinds of data source can be added here.".into());
                }
                Ok(kinds
                    .iter()
                    .map(|k| {
                        let fields: Vec<String> = k
                            .fields
                            .iter()
                            .map(|f| format!("{} ({}{}{})", f.key, f.label, if f.required { ", needed" } else { "" }, if f.kind == SourceFieldKind::Secret { ", a vault reference" } else { "" }))
                            .collect();
                        format!("{}: {} - {}; fields: {}", k.kind, k.label, k.about, fields.join(", "))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "dash_source_save" => {
                let d = SourceDraft { id: args.str("id").unwrap_or("").to_string(), kind: need("kind", "the kind of data source")?, name: need("name", "the data source's name")?, values: args.strings("values"), secrets: args.strings("secrets") };
                let id = self.port.save_source(&d).map_err(sentence)?;
                self.reload_sources();
                Ok(format!("{} was saved as {id}. Try it with dash_test_source.", d.name))
            }
            "dash_remove_source" => {
                let id = need("id", "the data source's id")?;
                match self.port.repair_plan(&id).map_err(sentence)? {
                    SourceRepair::NotInstalled { .. } => {}
                    _ => return Err(format!("{id} is not a source whose service is missing; nothing was removed.")),
                }
                self.port.remove_source(&id).map_err(sentence)?;
                self.reload_sources();
                Ok(format!("{id} was removed from the data sources."))
            }
            // F-SDK-9300: the port checks the name and writes the account's file; the open board's axis follows at once.
            "dash_set_zone" => {
                let z = args.str("zone").unwrap_or("").trim().to_string();
                self.port.set_zone_name(&z).map_err(sentence)?;
                self.zone = self.port.zone_offset_min();
                Ok(if z.is_empty() { "The time axis follows this machine's zone again.".to_string() } else { format!("The time axis follows {z} and it is kept for this account.") })
            }
            "dash_shares" => {
                let id = need("board", "the dashboard's id")?;
                let v = self.port.shares(&id).map_err(sentence)?;
                Ok(if v.is_empty() { "It is not shared.".to_string() } else { v.iter().map(|r| format!("{}: {}", r.name, if r.operator { "may run the panels again" } else { "looks only" })).collect::<Vec<_>>().join("\n") })
            }
            "dash_share_set" => {
                let id = need("board", "the dashboard's id")?;
                let with: Vec<ShareRow> = DashApp::parse_shares(args.str("accounts").unwrap_or(""));
                self.port.set_shares(&id, &with).map_err(sentence)?;
                Ok(if with.is_empty() { "It is not shared any more.".to_string() } else { format!("Shared with {}.", with.iter().map(|w| w.name.clone()).collect::<Vec<_>>().join(", ")) })
            }
            "dash_zoom" => {
                if self.board.is_none() {
                    return Err("No dashboard is open. Open one with dash_open.".into());
                }
                let (a, b) = (args.num("from_ms").ok_or("from_ms is needed")? as i64, args.num("to_ms").ok_or("to_ms is needed")? as i64);
                self.port.zoom(a, b).map_err(sentence)?;
                self.board = self.port.board();
                Ok("The panels show that window of time and load again.".into())
            }
            "dash_reset_window" => {
                if self.board.is_none() {
                    return Err("No dashboard is open. Open one with dash_open.".into());
                }
                self.reset_window();
                Ok("The panels show the time range of the tabs again.".into())
            }
            "dash_board_set" => {
                let id = need("board", "the dashboard's id")?;
                let (title, desc) = (text("title"), args.str("description").map(|d| d.trim().to_string()));
                let refresh = args.uint("refresh_s").map(|r| r as u32);
                self.change_spec(&id, |b| {
                    if let Some(t) = title {
                        b.title = t;
                    }
                    if let Some(d) = desc {
                        b.description = d;
                    }
                    if let Some(r) = refresh {
                        if !REFRESH.contains(&r) {
                            return Err("The refresh period is 0, 5, 10, 30, 60 or 300 seconds.".into());
                        }
                        b.refresh_s = r;
                    }
                    Ok("The details are changed.".into())
                })
            }
            "dash_panel_add" | "dash_panel_set" => {
                let id = need("board", "the dashboard's id")?;
                let adding = tool == "dash_panel_add";
                let panel = if adding { String::new() } else { need("panel", "the panel's id")? };
                let (title, kind, query, source, unit, text_, steps) = (text("title"), text("kind"), args.str("query").map(|q| q.trim().to_string()), args.str("source").map(|q| q.trim().to_string()), text("unit"), args.str("text").map(|q| q.trim().to_string()), text("thresholds"));
                let (min, max) = (args.num("min"), args.num("max"));
                self.change_spec(&id, |b| {
                    let visual = match &kind {
                        Some(k) => Some(parse_visual(k).ok_or_else(|| format!("`{k}` is not a kind of panel: line, area, bars, stacked bars, pie, donut, heatmap, stat, gauge, table or text."))?),
                        None => None,
                    };
                    let unit = match &unit {
                        Some(u) => Some(parse_unit(u).ok_or_else(|| format!("`{u}` is not a unit: none, percent, percent01, bytes, bytes per second, seconds or milliseconds."))?),
                        None => None,
                    };
                    let steps = match &steps {
                        Some(t) => Some(parse_steps(t)?),
                        None => None,
                    };
                    if adding {
                        if b.panels.len() >= MAX_PANELS {
                            return Err(format!("A dashboard holds {MAX_PANELS} panels at most."));
                        }
                        let new_id = (1..).map(|n| format!("p{n}")).find(|i| !b.panels.iter().any(|p| &p.id == i)).unwrap_or_default();
                        let row = b.panels.iter().map(|p| p.cell.y + p.cell.h).max().unwrap_or(0);
                        let mut p = PanelSpec::new(&new_id, title.as_deref().unwrap_or(""), visual.ok_or("the kind of the panel is needed")?);
                        p.cell = Cell { x: 0, y: row, w: 12, h: 6 };
                        b.panels.push(p);
                    }
                    let p = if adding { b.panels.last_mut() } else { b.panels.iter_mut().find(|p| p.id == panel) }.ok_or_else(|| format!("The dashboard has no panel {panel}."))?;
                    if let Some(t) = title {
                        p.title = t;
                    }
                    if let Some(v) = visual {
                        p.visual = v;
                    }
                    if let Some(q) = query {
                        p.query = q;
                    }
                    if let Some(s) = source {
                        p.source = s;
                    }
                    if let Some(u) = unit {
                        p.unit = u;
                    }
                    if let Some(t) = text_ {
                        p.text = t;
                    }
                    if let Some(s) = steps {
                        p.steps = s;
                    }
                    (p.min, p.max) = (min.or(p.min), max.or(p.max));
                    Ok(format!("The panel {} is {}.", p.id, if adding { "added" } else { "changed" }))
                })
            }
            "dash_panel_place" => {
                let (id, panel) = (need("board", "the dashboard's id")?, need("panel", "the panel's id")?);
                let (x, y, w, h) = (args.num("x"), args.num("y"), args.num("w"), args.num("h"));
                self.change_spec(&id, |b| {
                    let i = b.panels.iter().position(|p| p.id == panel).ok_or_else(|| format!("The dashboard has no panel {panel}."))?;
                    let mut c = b.panels[i].cell;
                    c.w = w.map_or(c.w, |v| v as i32).clamp(2, super::edit::COLS);
                    c.h = h.map_or(c.h, |v| v as i32).clamp(2, 40);
                    c.x = x.map_or(c.x, |v| v as i32).clamp(0, super::edit::COLS - c.w);
                    c.y = y.map_or(c.y, |v| v as i32).max(0);
                    if let Some(o) = b.panels.iter().enumerate().find(|(j, p)| *j != i && c.x < p.cell.x + p.cell.w && p.cell.x < c.x + c.w && c.y < p.cell.y + p.cell.h && p.cell.y < c.y + c.h) {
                        return Err(format!("That would cover the panel {}.", o.1.title));
                    }
                    b.panels[i].cell = c;
                    Ok(format!("The panel {panel} is at column {} row {}, {} wide and {} high.", c.x + 1, c.y + 1, c.w, c.h))
                })
            }
            "dash_panel_duplicate" | "dash_panel_remove" => {
                let (id, panel) = (need("board", "the dashboard's id")?, need("panel", "the panel's id")?);
                let remove = tool == "dash_panel_remove";
                self.change_spec(&id, |b| {
                    let i = b.panels.iter().position(|p| p.id == panel).ok_or_else(|| format!("The dashboard has no panel {panel}."))?;
                    if remove {
                        b.panels.remove(i);
                        return Ok(format!("The panel {panel} is removed."));
                    }
                    if b.panels.len() >= MAX_PANELS {
                        return Err(format!("A dashboard holds {MAX_PANELS} panels at most."));
                    }
                    let new_id = (1..).map(|n| format!("p{n}")).find(|i| !b.panels.iter().any(|p| &p.id == i)).unwrap_or_default();
                    let row = b.panels.iter().map(|p| p.cell.y + p.cell.h).max().unwrap_or(0);
                    let mut c = b.panels[i].clone();
                    c.id = new_id.clone();
                    c.title = format!("{} copy", c.title);
                    c.cell = Cell { x: 0, y: row, ..c.cell };
                    b.panels.push(c);
                    Ok(format!("The panel {panel} is copied as {new_id}."))
                })
            }
            "dash_var_set" => {
                let (id, name, kind) = (need("board", "the dashboard's id")?, need("name", "the variable's name")?, need("kind", "the kind of the variable")?);
                let opts: Vec<String> = args.str("options").unwrap_or("").split(',').map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
                let (query, source) = (text("query"), text("source"));
                self.change_spec(&id, |b| {
                    let k = match kind.to_ascii_lowercase().as_str() {
                        "choices" | "custom" if !opts.is_empty() => iyakki_ui_sdk::dash::VarKind::Custom(opts.clone()),
                        "steps" | "interval" if !opts.is_empty() => iyakki_ui_sdk::dash::VarKind::Interval(opts.clone()),
                        "choices" | "custom" | "steps" | "interval" => return Err("the options are needed, separated by commas".into()),
                        "query" => iyakki_ui_sdk::dash::VarKind::Query { source: source.clone().ok_or("the data source of a query variable is needed")?, query: query.clone().ok_or("the query of a query variable is needed")? },
                        other => return Err(format!("`{other}` is not a kind of variable: choices, steps or query.")),
                    };
                    let current = match &k {
                        iyakki_ui_sdk::dash::VarKind::Custom(o) | iyakki_ui_sdk::dash::VarKind::Interval(o) => o.iter().take(1).cloned().collect(),
                        iyakki_ui_sdk::dash::VarKind::Query { .. } => Vec::new(),
                    };
                    match b.variables.iter_mut().find(|v| v.name == name) {
                        Some(v) => {
                            v.kind = k;
                            v.current = current;
                        }
                        None => b.variables.push(iyakki_ui_sdk::dash::VarSpec { name: name.clone(), label: String::new(), kind: k, current, multi: false }),
                    }
                    Ok(format!("The variable ${name} is set."))
                })
            }
            "dash_var_remove" => {
                let (id, name) = (need("board", "the dashboard's id")?, need("name", "the variable's name")?);
                self.change_spec(&id, |b| {
                    let before = b.variables.len();
                    b.variables.retain(|v| v.name != name);
                    if b.variables.len() == before {
                        return Err(format!("The dashboard has no variable {name}."));
                    }
                    Ok(format!("The variable ${name} is removed."))
                })
            }
            _ => Err(format!("DASH has no tool named {tool}.")),
        }
    }
}

/// The most characters of an exported text one tool answer carries.
const ANSWER_CHARS: usize = 6000;
