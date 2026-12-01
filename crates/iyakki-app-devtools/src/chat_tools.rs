//! The chat tools of DEV TOOLS (row F-SDK-982): a free read of the tools and of the output, and an asking tool for what a button does (run a tool on a text,
//! copy the output, stop a ping or a port check). A tool types into the same boxes and presses the same button as the screen, so a `@/path` file read, the
//! ping and the port check keep their rules and audit lines in the port. The QR maker has its own buttons (kinds of code, saving a picture into the
//! person's folder) and stays on the screen.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::devtools::tools::{Kind, TOOLS};
use iyakki_ui_sdk::toolargs::Args;

use super::{DevToolsApp, T_COPY, T_STOP};

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("devtools_list", "List the developer tools with what each does, its buttons, and whether it has a second box or a switch", none, false),
        ToolSpec::new("devtools_output", "Read what the last run wrote (a ping or a port check is followed while it runs)", none, false),
        ToolSpec::new(
            "devtools_run",
            "Run a developer tool on a text (tool name such as JSON, Base64, Hash, Regex, Diff; action is a button label or its number, the first by default; input is the first box, aux the second box, ignore_case the switch). `@/path` in the input reads that file if the account may. Ping and Ports open network connections",
            "{\"type\":\"object\",\"properties\":{\"tool\":{\"type\":\"string\"},\"action\":{\"type\":\"string\"},\"input\":{\"type\":\"string\"},\"aux\":{\"type\":\"string\"},\"flag\":{\"type\":\"boolean\"}},\"required\":[\"tool\",\"input\"]}",
            true,
        ),
        ToolSpec::new("devtools_copy", "Copy the output to the clipboard", none, true),
        ToolSpec::new("devtools_stop", "Stop the running ping or port check", none, true),
    ]
}

impl DevToolsApp {
    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's button uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "devtools_list" => Ok(TOOLS
                .iter()
                .map(|t| {
                    let buttons = if t.kind == Kind::Qr { "its own buttons on the screen".to_string() } else { t.actions.iter().map(|(l, _)| *l).collect::<Vec<_>>().join(", ") };
                    let mut s = format!("{}: {} Buttons: {buttons}.", t.name, t.blurb);
                    if let Some((label, _, _)) = t.aux {
                        s.push_str(&format!(" Second box: {label}."));
                    }
                    if let Some(l) = t.toggle {
                        s.push_str(&format!(" Switch: {l}."));
                    }
                    s
                })
                .collect::<Vec<_>>()
                .join("\n")),
            "devtools_output" => {
                self.poll_job();
                let o = &self.out;
                let state = if self.running { "\n(still running)" } else { "" };
                if o.text.is_empty() {
                    return Ok(format!("Nothing has been run yet.{state}"));
                }
                if o.err {
                    return Err(o.text.clone());
                }
                Ok(format!("{}{state}", o.text))
            }
            "devtools_run" => {
                let wanted = args.str("tool").unwrap_or("").trim().to_lowercase();
                let at = TOOLS.iter().position(|t| t.name.to_lowercase() == wanted).ok_or_else(|| format!("There is no tool named \u{201c}{wanted}\u{201d}. Use devtools_list."))?;
                let t = &TOOLS[at];
                if t.kind == Kind::Qr {
                    return Err("The QR maker is used on the screen: it has its own buttons and saves pictures into your folder.".into());
                }
                let act = match args.str("action").map(str::trim).filter(|a| !a.is_empty()) {
                    None => 0,
                    Some(a) => match a.parse::<usize>() {
                        Ok(n) if n >= 1 && n <= t.actions.len() => n - 1,
                        _ => t.actions.iter().position(|(l, _)| l.eq_ignore_ascii_case(a)).ok_or_else(|| format!("{} has no button \u{201c}{a}\u{201d}. Its buttons: {}.", t.name, t.actions.iter().map(|(l, _)| *l).collect::<Vec<_>>().join(", ")))?,
                    },
                };
                self.select(at);
                self.set_input(args.str("input").unwrap_or(""));
                if t.aux.is_some() {
                    self.set_aux(args.str("aux").unwrap_or(""));
                }
                if t.toggle.is_some() {
                    self.flags[at] = args.bool("flag").unwrap_or(false);
                }
                self.run(act);
                if self.running {
                    return Ok(format!("{} started. Read it with devtools_output; stop it with devtools_stop.", t.actions[act].0));
                }
                if self.out.err {
                    Err(self.out.text.clone())
                } else {
                    Ok(self.out.text.clone())
                }
            }
            "devtools_copy" => {
                if self.out.text.is_empty() {
                    return Err("There is no output to copy.".into());
                }
                self.press(T_COPY);
                Ok("Copied the output.".into())
            }
            "devtools_stop" => {
                if !self.running {
                    return Err("Nothing is running.".into());
                }
                self.press(T_STOP);
                self.poll_job();
                Ok("Stopped.".into())
            }
            _ => Err(format!("DEV TOOLS has no tool named {tool}.")),
        }
    }
}
