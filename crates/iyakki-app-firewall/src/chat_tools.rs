//! The chat tool of FIREWALL (row F-SDK-261): one free read that answers the headline (on, off, not protected, a change waiting) and the lines of the Firewall
//! screen. It reads through the function the screen's "Read again" calls (`FirewallPort::facts`, which writes the audit line `firewall.tile.read`), so the
//! words are the screen's own. The screen has no switch, so no asking tool is needed here: the rules change through the Settings tools, which ask
//! (`firewall_outgoing_set`, `firewall_vpn_local_set`), and the screen's one button only opens that page.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::firewall::{summary, FwStatus};

use super::FirewallApp;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    vec![ToolSpec::new(
        "firewall_status",
        "Say what the Firewall screen says: whether the firewall is on, off, not protecting or has a change waiting for Keep or Undo, then the lines of the screen (incoming rules, the outgoing part, problems, connections blocked lately). Changes nothing.",
        "{\"type\":\"object\",\"properties\":{}}",
        false,
    )]
}

impl FirewallApp {
    /// Run one of the app's tools (what the person's assistant asked).
    pub fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "firewall_status" => {
                // the same read as the screen's "Read again": the port writes the audit line, the screen shows the same lines
                self.refresh();
                if let Some(e) = self.refusal() {
                    return Err(e.to_string());
                }
                let Some(facts) = self.facts.clone() else { return Err("The firewall state is not available now.".into()) };
                let headline = match &facts.status {
                    FwStatus::On => "The firewall is on.",
                    FwStatus::Pending { .. } => "A firewall change is waiting for Keep or Undo.",
                    FwStatus::Off | FwStatus::OffThisBoot => "The firewall is off.",
                    FwStatus::NotProtected(_) | FwStatus::Unavailable(_) => "This computer is not protected by the firewall.",
                };
                let mut out = headline.to_string();
                for l in summary(&facts) {
                    out.push('\n');
                    out.push_str(&l.text);
                }
                Ok(out)
            }
            _ => Err(format!("the Firewall screen has no tool {tool}")),
        }
    }
}
