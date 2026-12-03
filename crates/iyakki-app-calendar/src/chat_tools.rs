//! The chat tools of the CALENDAR screen (row F-SDK-2490): what the person sees and the switches of the screen, which the chat's store tools (`calendar_list`, `calendar_add`,
//! `calendar_delete`, `alarm_list`, `alarm_set`, `alarm_delete`, row F-CAL-02) do not cover. A free read of one day as the screen draws it (events and the alarms that are
//! shown), an asking tool for the view (the page, the day, the alarms in the month), and an asking tool for the on/off switch of one alarm. Each calls the function the
//! screen's control calls, so the refusals and the audit lines are the screen's own.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;

use super::port::days_from_civil;
use super::{CalendarApp, Tab};

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("calendar_day", "Say what the Calendar screen shows for one day: its events and the alarms that are shown (date YYYY-MM-DD, empty for the day that is selected)", "{\"type\":\"object\",\"properties\":{\"date\":{\"type\":\"string\"}}}", false),
        ToolSpec::new("calendar_view_set", "Set what the Calendar screen shows (page: calendar or clock; date YYYY-MM-DD; alarms: show or hide the alarms among the day's plan)", "{\"type\":\"object\",\"properties\":{\"page\":{\"type\":\"string\"},\"date\":{\"type\":\"string\"},\"alarms\":{\"type\":\"boolean\"}}}", true),
        ToolSpec::new("calendar_alarm_switch", "Switch one alarm on or off, as its switch on the Clock page does (the alarm's id from alarm_list; on: true or false)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"on\":{\"type\":\"boolean\"}},\"required\":[\"id\",\"on\"]}", true),
    ]
}

/// A date typed as `YYYY-MM-DD` (a real day of the calendar).
fn parse_date(s: &str) -> Result<(i64, u32, u32), String> {
    let bad = || "Write the date as YYYY-MM-DD.".to_string();
    let mut it = s.trim().split('-');
    let (y, m, d) = (it.next().and_then(|x| x.parse::<i64>().ok()), it.next().and_then(|x| x.parse::<u32>().ok()), it.next().and_then(|x| x.parse::<u32>().ok()));
    let (Some(y), Some(m), Some(d), None) = (y, m, d, it.next()) else { return Err(bad()) };
    if !(1..=12).contains(&m) || d == 0 || d > 31 || !(1900..=2200).contains(&y) {
        return Err(bad());
    }
    // a day that is not in the month (the 31st of April) is refused too
    let next = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
    if d as i64 > next - days_from_civil(y, m, 1) {
        return Err(bad());
    }
    Ok((y, m, d))
}

impl CalendarApp {
    /// Run one of the app's tools (what the person's assistant asked).
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "calendar_day" => {
                let (y, m, d) = match args.str("date").filter(|s| !s.trim().is_empty()) {
                    Some(s) => parse_date(s)?,
                    None => self.cur,
                };
                let items = self.items(days_from_civil(y, m, d));
                if items.is_empty() {
                    return Ok(format!("{y}-{m:02}-{d:02}: nothing planned."));
                }
                let mut out = format!("{y}-{m:02}-{d:02}:");
                for it in items {
                    out.push_str(&format!("\n{} {}{}{}{}", it.when, if it.alarm { "alarm " } else { "" }, it.title, if it.off { " (off)" } else { "" }, if it.by_assistant { " (made by the assistant)" } else { "" }));
                }
                Ok(out)
            }
            "calendar_view_set" => {
                let date = match args.str("date").filter(|s| !s.trim().is_empty()) {
                    Some(s) => Some(parse_date(s)?),
                    None => None,
                };
                let tab = match args.str("page").map(|p| p.trim().to_lowercase()) {
                    None => None,
                    Some(p) if p == "calendar" => Some(Tab::Calendar),
                    Some(p) if p == "clock" => Some(Tab::Clock),
                    Some(_) => return Err("The page is calendar or clock.".into()),
                };
                if let Some((y, m, d)) = date {
                    self.go_to(y, m, d);
                }
                if let Some(t) = tab {
                    self.tab = t;
                }
                if let Some(a) = args.bool("alarms") {
                    self.show_alarms = a;
                }
                let (y, m, d) = self.cur;
                Ok(format!("The screen shows the {} on {y}-{m:02}-{d:02}, alarms {}.", if self.tab == Tab::Clock { "clock" } else { "calendar" }, if self.show_alarms { "shown" } else { "hidden" }))
            }
            "calendar_alarm_switch" => {
                let id = args.str("id").unwrap_or("").trim().to_string();
                let Some(on) = args.bool("on") else { return Err("Say on: true or false.".into()) };
                let Some(i) = self.port.alarms().iter().position(|a| a.id == id) else { return Err(format!("There is no alarm {id}.")) };
                if self.port.alarms()[i].enabled == on {
                    return Ok(format!("The alarm is already {}.", if on { "on" } else { "off" }));
                }
                self.status = None;
                self.switch_alarm(i);
                match self.status.clone() {
                    Some((e, false)) => Err(e),
                    _ => Ok(format!("The alarm is {}.", if on { "on" } else { "off" })),
                }
            }
            _ => Err(format!("CALENDAR has no tool named {tool}.")),
        }
    }
}
