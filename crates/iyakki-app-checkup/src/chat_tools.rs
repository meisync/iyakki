//! The chat tools of CHECK-UP (row F-SDK-982): a free read of the steps and their results, and one asking tool for every button that starts, stops or hands
//! on a step. Each tool calls the function the button calls. What only the person can say (did you see the bars, did you hear the tone, touch the target,
//! press three keys) is not a tool: the person answers it on the screen. The camera and the microphone start only through an asking tool and show the same
//! sign as a press does.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::checkup::{summary, Outcome, StepId};
use iyakki_ui_sdk::toolargs::Args;

use super::CheckupApp;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let step = "{\"type\":\"object\",\"properties\":{\"step\":{\"type\":\"string\"}},\"required\":[\"step\"]}";
    vec![
        ToolSpec::new("checkup_status", "List the check-up steps with how each ended (pass, fail, skipped, not done), what was found and what to do about it", none, false),
        ToolSpec::new("checkup_run_step", "Start a check-up step (display, touch, keyboard, pointer, speaker, microphone, camera, monitor, network, wifi, bluetooth, power, gpu, usb). The machine steps end at once; the others wait for the person's own answer on the screen; the microphone and the camera show their sign", step, true),
        ToolSpec::new("checkup_skip_step", "Skip a check-up step (the step name)", step, true),
        ToolSpec::new("checkup_stop", "Stop the step that runs now (tone, recording or camera); nothing is kept", none, true),
        ToolSpec::new("checkup_again", "Check everything again from the start (the results so far are dropped)", none, true),
        ToolSpec::new("checkup_fix", "Press the fix button of a step that failed: it opens the settings page where the person does it (the step name)", step, true),
        ToolSpec::new("checkup_share", "Open the diagnostics preview with the check-up result; the person reads it and saves it; nothing is sent anywhere", none, true),
    ]
}

fn step_named(name: &str) -> Result<usize, String> {
    let n = name.trim().to_lowercase();
    StepId::ALL.iter().position(|s| s.id() == n).ok_or_else(|| format!("There is no step named \u{201c}{name}\u{201d}. The steps are: {}.", StepId::ALL.iter().map(|s| s.id()).collect::<Vec<_>>().join(", ")))
}

fn outcome_word(o: Outcome) -> &'static str {
    match o {
        Outcome::Pending => "not done yet",
        Outcome::Pass => "pass",
        Outcome::Fail => "fail",
        Outcome::Skipped => "skipped",
    }
}

impl CheckupApp {
    /// A step's line for a tool.
    fn line(&self, i: usize) -> String {
        let r = &self.results[i];
        let mut s = format!("{}: {}", r.id.id(), outcome_word(r.outcome));
        if !r.note.is_empty() {
            s.push_str(&format!(" \u{2013} {}", r.note));
        }
        if !r.advice.is_empty() {
            s.push_str(&format!(" ({})", r.advice));
        }
        s
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's button uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let step = || step_named(args.str("step").unwrap_or(""));
        self.msg = None;
        match tool {
            "checkup_status" => {
                self.poll();
                let mut out = vec![summary(&self.results)];
                out.extend((0..self.results.len()).map(|i| self.line(i)));
                Ok(out.join("\n"))
            }
            "checkup_run_step" => {
                let i = step()?;
                if self.active.is_some() {
                    return Err("A step is running; stop it or let the person answer it first.".into());
                }
                self.begin(i);
                self.poll();
                if self.active.is_some() {
                    Ok(format!("Started {}; it waits for the person on the screen.", StepId::ALL[i].id()))
                } else {
                    Ok(self.line(i))
                }
            }
            "checkup_skip_step" => {
                let i = step()?;
                self.select(i);
                self.skip();
                Ok(self.line(i))
            }
            "checkup_stop" => {
                if self.active.is_none() {
                    return Err("Nothing is running.".into());
                }
                self.end_active();
                Ok("Stopped. Nothing was kept.".into())
            }
            "checkup_again" => {
                self.again();
                Ok(format!("Checking again. {}", summary(&self.results)))
            }
            "checkup_fix" => {
                let i = step()?;
                self.select(i);
                match self.results[i].fix.as_ref().map(|f| f.label) {
                    Some(label) => {
                        self.do_fix();
                        Ok(format!("{label}: opened."))
                    }
                    None => Err(format!("{} has no fix button.", StepId::ALL[i].id())),
                }
            }
            "checkup_share" => {
                self.share();
                match &self.msg {
                    Some((e, false)) => Err(e.clone()),
                    _ => Ok("The diagnostics preview is open; the person reads it and saves it.".into()),
                }
            }
            _ => Err(format!("CHECK-UP has no tool named {tool}.")),
        }
    }
}
