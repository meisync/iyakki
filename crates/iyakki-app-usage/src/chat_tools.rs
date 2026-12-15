//! The chat tools of USAGE (row F-SDK-220): a free read that answers the figures of the screen for a range and a scope, and an asking tool that sets
//! the range and the scope the screen shows. Both call what the screen's controls call (`UsagePort::series`, `set_range`, `toggle_everyone`), so the
//! refusals are the screen's own: everyone's usage is only for a person the port lets.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::usage::{fmt_tokens, Range, Scope, UsageError};

use super::UsageApp;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let schema = "{\"type\":\"object\",\"properties\":{\"range\":{\"type\":\"string\",\"description\":\"day, week, month, 3 months or year\"},\"scope\":{\"type\":\"string\",\"description\":\"mine, or everyone (administrators)\"}}}";
    vec![
        ToolSpec::new("usage_report", "Say how many tokens each model used (range: day, week, month, 3 months or year; scope: mine, or everyone for an administrator); the figures of the Usage screen", schema, false),
        ToolSpec::new("usage_view_set", "Set the range and the scope the Usage screen shows (range, scope)", schema, true),
    ]
}

/// A range named in words (`day`, `week`, `month`, `3 months`, `year`, any case).
fn range_named(s: &str) -> Option<Range> {
    let s = s.trim().to_lowercase();
    Range::ALL.iter().copied().find(|r| r.label().to_lowercase() == s || (*r == Range::Months && (s == "months" || s == "3months" || s == "quarter")))
}

fn scope_named(s: &str) -> Result<Scope, String> {
    match s.trim().to_lowercase().as_str() {
        "mine" | "me" | "own" | "only me" => Ok(Scope::Mine),
        "everyone" | "all" => Ok(Scope::Everyone),
        _ => Err("The scope is mine or everyone.".into()),
    }
}

impl UsageApp {
    /// Run one of the app's tools (what the person's assistant asked).
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let range = match args.str("range") {
            Some(r) => range_named(r).ok_or_else(|| "The range is day, week, month, 3 months or year.".to_string())?,
            None => self.range(),
        };
        let scope = match args.str("scope") {
            Some(s) => Some(scope_named(s)?),
            None => None,
        };
        if !self.loaded {
            self.load();
        }
        match tool {
            "usage_report" => {
                let scope = scope.unwrap_or(if self.everyone() { Scope::Everyone } else { Scope::Mine });
                if scope == Scope::Everyone && !self.can_all {
                    return Err(UsageError::Denied.sentence().into());
                }
                let s = self.port.series(range, scope).map_err(|e| e.sentence().to_string())?;
                let who = if scope == Scope::Everyone { "everyone" } else { "you" };
                if s.calls == 0 {
                    return Ok(format!("No model calls in the last {} for {who}.", range.label().to_lowercase()));
                }
                let mut out = format!("{} for {who}: {} calls, {} tokens sent, {} tokens back.", range.label(), s.calls, fmt_tokens(s.input), fmt_tokens(s.output));
                for (m, t) in s.models.iter().zip(s.totals.iter()) {
                    out.push_str(&format!("\n{m}: {}", fmt_tokens(*t)));
                }
                Ok(out)
            }
            "usage_view_set" => {
                if scope == Some(Scope::Everyone) && !self.can_all {
                    return Err(UsageError::Denied.sentence().into());
                }
                self.set_range(range);
                if let Some(s) = scope {
                    if (s == Scope::Everyone) != self.everyone() {
                        self.toggle_everyone();
                    }
                }
                if let Some(e) = self.refusal() {
                    return Err(e.into());
                }
                Ok(format!("The screen shows {} for {}.", range.label().to_lowercase(), if self.everyone() { "everyone" } else { "you" }))
            }
            _ => Err(format!("USAGE has no tool named {tool}.")),
        }
    }
}
