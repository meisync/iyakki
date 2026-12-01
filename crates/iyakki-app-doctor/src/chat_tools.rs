//! The chat tools of DOCTOR (row F-SDK-904): free reads of the findings, a new check and the exact text of the support bundle, and asking tools for what
//! changes something: a finding's fix button, saving the bundle (the text is the one the preview shows, saved in the home folder or on a stick DISKS opened),
//! and keeping developer mode on four more hours (administrators). Each tool calls the function the screen's button calls. Nothing is sent anywhere.
//! The names differ from the core's older `doctor_report` so the two never meet under one name.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::doctor::{severity_word, summary, FixAction};
use iyakki_ui_sdk::toolargs::Args;

use super::DoctorApp;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("doctor_findings", "List what is wrong with this computer in plain words (id, severity, sentence, the fix button's label; administrators also see the technical detail)", none, false),
        ToolSpec::new("doctor_check", "Check the computer again (reads the machine; the slow reads come in a moment later)", none, false),
        ToolSpec::new("doctor_share_preview", "Show the exact text of the redacted support bundle that Save would write", none, false),
        ToolSpec::new("doctor_manual_list", "List the manual test checklists a person goes through on this computer (id, area, state, which computers, how many steps answered); only_open=true lists the ones that still need a person", "{\"type\":\"object\",\"properties\":{\"only_open\":{\"type\":\"boolean\"}}}", false),
        ToolSpec::new("doctor_manual_steps", "Show the steps of one manual test checklist with what to expect and the answers so far (id of the checklist)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", false),
        ToolSpec::new("doctor_manual_record", "Write the person's OWN answer for one step of a manual test (id of the checklist, step number from 1, verdict pass, fail, cannot-test or skip, optional note). Only what the person told you they saw or heard, never a guess; a skip writes nothing", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"step\":{\"type\":\"integer\"},\"verdict\":{\"type\":\"string\"},\"note\":{\"type\":\"string\"}},\"required\":[\"id\",\"step\",\"verdict\"]}", true),
        ToolSpec::new("doctor_manual_machine", "Keep which computer this is for the manual tests (only the kind the person names; answers are refused until it is set; never guess it from the hardware)", "{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"}},\"required\":[\"kind\"]}", true),
        ToolSpec::new("doctor_manual_export", "Write all manual test answers as one file for the team", none, true),
        ToolSpec::new("doctor_manual_import", "Merge the manual test files other machines sent (the import folder and the sticks DISKS opened)", none, true),
        ToolSpec::new("doctor_fix", "Press the fix button of a finding (id of the finding): it opens the Settings page where the person does the thing", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("doctor_share_save", "Save the support bundle (the text of doctor_share_preview) as a file; dest is the number of the place from doctor_share_preview's list, 1 is my home folder (default)", "{\"type\":\"object\",\"properties\":{\"dest\":{\"type\":\"integer\"}}}", true),
        ToolSpec::new("doctor_devmode_extend", "Keep developer mode on four more hours when a finding offers it (administrators)", none, true),
    ]
}

impl DoctorApp {
    /// The words the screen said after the action, as the answer of a tool; a refusal is the `Err`.
    fn said(&self, otherwise: &str) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok(otherwise.to_string()),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's button uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        self.status = None;
        match tool {
            "doctor_findings" => {
                self.poll_slow();
                let mut out = vec![summary(&self.found)];
                if self.checking {
                    out.push("(the slow reads are still coming in)".into());
                }
                for f in &self.found {
                    let mut line = format!("{}: {}: {}", f.id, severity_word(f.severity), f.text);
                    if let Some(fix) = &f.fix {
                        line.push_str(&format!(" [fix: {}]", fix.label));
                    }
                    if self.admin && !f.detail.is_empty() {
                        line.push_str(&format!(" ({})", f.detail));
                    }
                    out.push(line);
                }
                Ok(out.join("\n"))
            }
            "doctor_manual_list" => {
                self.ensure_manual()?;
                let only_open = args.bool("only_open").unwrap_or(false);
                let Some((t, _)) = self.manual_tab_mut() else { return Err(crate::MANUAL_LATER.into()) };
                let (done, total, open, failed) = t.counts();
                let mut out = vec![format!("{done} of {total} steps answered, {open} scenarios still open, {failed} failed. This computer: {}", if t.data.machine.is_empty() { "not picked yet (doctor_manual_machine)" } else { t.data.machine.as_str() })];
                for s in &t.data.scenarios {
                    if only_open && !(s.needs_person && s.state != iyakki_ui_sdk::manual::State::Pass) {
                        continue;
                    }
                    let answered = s.verdicts.iter().filter(|v| v.is_some()).count();
                    out.push(format!("{}: {} ({}): {}, {answered} of {} steps answered, {}", s.id, s.title, s.area, s.state.label(), s.steps.len(), s.machines));
                }
                Ok(out.join("\n"))
            }
            "doctor_manual_steps" => {
                self.ensure_manual()?;
                let id = args.str("id").unwrap_or("");
                let Some((t, _)) = self.manual_tab_mut() else { return Err(crate::MANUAL_LATER.into()) };
                let s = t.data.scenarios.iter().find(|s| s.id == id).ok_or("There is no checklist with that id. Use doctor_manual_list.")?;
                let mut out = vec![format!("{}: {} ({}), {}", s.id, s.title, s.area, s.state.label())];
                out.extend(s.prereq.iter().map(|p| format!("Before you start: {p}")));
                for (i, st) in s.steps.iter().enumerate() {
                    out.push(format!("{}. {} Expect: {} [{}]", i + 1, st.text, st.expect, s.verdicts[i].map(|v| v.label()).unwrap_or("not answered")));
                }
                Ok(out.join("\n"))
            }
            "doctor_manual_record" => {
                self.ensure_manual()?;
                let id = args.str("id").unwrap_or("").to_string();
                let step = args.uint("step").unwrap_or(0) as usize;
                let verdict = match args.str("verdict").unwrap_or("").to_lowercase().replace([' ', '_'], "-").as_str() {
                    "pass" => iyakki_ui_sdk::manual::Verdict::Pass,
                    "fail" => iyakki_ui_sdk::manual::Verdict::Fail,
                    "cannot-test" | "cannot" => iyakki_ui_sdk::manual::Verdict::CannotTest,
                    "skip" => iyakki_ui_sdk::manual::Verdict::Skip,
                    _ => return Err("The verdict is pass, fail, cannot-test or skip.".into()),
                };
                let note = args.str("note").unwrap_or("").to_string();
                let Some((t, port)) = self.manual_tab_mut() else { return Err(crate::MANUAL_LATER.into()) };
                let si = t.data.scenarios.iter().position(|s| s.id == id).ok_or("There is no checklist with that id. Use doctor_manual_list.")?;
                if step == 0 || step > t.data.scenarios[si].steps.len() {
                    return Err(format!("The steps of {id} are numbered 1 to {}.", t.data.scenarios[si].steps.len()));
                }
                if !note.is_empty() {
                    t.notes[si] = note.chars().take(iyakki_ui_sdk::manual::MAX_NOTE).collect();
                }
                t.msg = None;
                t.record_step(si, step - 1, verdict, port);
                match t.msg.clone() {
                    Some((m, false)) => Err(m),
                    _ => Ok(format!("Step {step} of {id}: {}. The checklist is now: {}.", verdict.label().to_lowercase(), t.data.scenarios[si].state.label())),
                }
            }
            "doctor_manual_machine" => {
                self.ensure_manual()?;
                let kind = args.str("kind").unwrap_or("").to_string();
                let Some((t, port)) = self.manual_tab_mut() else { return Err(crate::MANUAL_LATER.into()) };
                let at = t.data.kinds.iter().position(|(k, _)| *k == kind).ok_or_else(|| format!("The computers are: {}.", t.data.kinds.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ")))?;
                t.msg = None;
                t.pick(at, port);
                match t.msg.clone() {
                    Some((m, true)) => Ok(m),
                    Some((m, false)) => Err(m),
                    None => Ok("Done.".into()),
                }
            }
            "doctor_manual_export" | "doctor_manual_import" => {
                self.ensure_manual()?;
                let Some((t, port)) = self.manual_tab_mut() else { return Err(crate::MANUAL_LATER.into()) };
                t.msg = None;
                if tool == "doctor_manual_export" {
                    t.export(port);
                } else {
                    t.import(port);
                }
                match t.msg.clone() {
                    Some((m, true)) => Ok(m),
                    Some((m, false)) => Err(m),
                    None => Ok("Done.".into()),
                }
            }
            "doctor_check" => {
                self.check();
                Ok(format!("Checked again. {}", summary(&self.found)))
            }
            "doctor_share_preview" => {
                let text = self.port.build_share();
                let dests = self.port.share_dests();
                self.port.audit("doctor.share.preview", "");
                let places = dests.iter().enumerate().map(|(i, d)| format!("{}: {}", i + 1, d.label)).collect::<Vec<_>>().join(", ");
                Ok(format!("{text}\nPlaces to save: {places}"))
            }
            "doctor_fix" => {
                let id = args.str("id").unwrap_or("");
                let at = self.found.iter().position(|f| f.id == id).ok_or("There is no finding with that id. Use doctor_findings.")?;
                if self.found[at].fix.is_none() {
                    return Err("That finding has no fix button.".into());
                }
                let label = self.found[at].fix.as_ref().map(|f| f.label).unwrap_or("");
                self.do_fix(at);
                match self.status.clone() {
                    Some((t, true)) => Ok(t),
                    Some((t, false)) => Err(t),
                    None => Ok(format!("{label}: opened.")),
                }
            }
            "doctor_share_save" => {
                let dest = args.uint("dest").unwrap_or(1) as usize;
                if dest == 0 {
                    return Err("The places are numbered from 1.".into());
                }
                self.open_share();
                let n = self.share.as_ref().map(|s| s.dests.len()).unwrap_or(0);
                if dest > n {
                    self.share = None;
                    return Err(format!("There is no place {dest}; there {} {n}.", if n == 1 { "is" } else { "are" }));
                }
                self.save_to(dest - 1);
                self.share = None;
                self.said("Saved.")
            }
            "doctor_devmode_extend" => {
                if !self.admin {
                    return Err("Only an administrator can change developer mode.".into());
                }
                let at = self.found.iter().position(|f| matches!(f.fix.as_ref().map(|x| &x.action), Some(FixAction::ExtendDeveloperMode))).ok_or("No finding offers to keep developer mode on right now.")?;
                self.do_fix(at);
                self.said("Done.")
            }
            _ => Err(format!("DOCTOR has no tool named {tool}.")),
        }
    }
}
