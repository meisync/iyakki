//! Fleet work, the clock schedule of quiet hours (F-FLEET-35).
//!
//! * On the **master**: `22:00-06:30` or `mon-fri 22:00-06:30` switches quiet hours on at the start of the window (with the rule the person
//!   chose: finish what runs, or pause it) and off at its end, by the local clock of this computer.
//! * On a **host**: its own window makes it drain (take nothing new, finish what it holds) when the window starts, and take work again
//!   when it ends. A drain the person started is never ended by the schedule.
//!
//! The schedule acts only when the clock CROSSES a window edge, so a person who switched quiet hours on or off by hand is not overruled
//! again at the next pass. It is kept in `fleet/work/schedule.json`; the wall clock is a closure (minutes since Sunday 00:00, local time) that
//! the door sets from the system's time zone, and a computer without one never acts and says so.

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_work_model::QuietRule;
use serde::{Deserialize, Serialize};

use super::*;

const DAY_MIN: u32 = 24 * 60;
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// A window of the day, on some days of the week (the day it STARTS on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuietSchedule {
    /// Bit 0 is Sunday.
    days: u8,
    from: u32,
    to: u32,
    text: String,
}

fn hhmm(s: &str) -> Result<u32, String> {
    let (h, m) = s.split_once(':').ok_or_else(|| format!("{s:?} is not a time like 22:00"))?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| format!("{s:?} is not a time like 22:00"))?, m.parse().map_err(|_| format!("{s:?} is not a time like 22:00"))?);
    if h > 23 || m > 59 || s.len() > 5 {
        return Err(format!("{s:?} is not a time of day (00:00 to 23:59)"));
    }
    Ok(h * 60 + m)
}

fn day_bit(name: &str) -> Result<u8, String> {
    DAYS.iter().position(|d| *d == name).map(|i| 1u8 << i).ok_or_else(|| format!("{name:?} is not a day (sun mon tue wed thu fri sat)"))
}

impl QuietSchedule {
    /// `22:00-06:30`, `mon-fri 22:00-06:30`, `sat,sun 00:00-23:59`. No days named: every day.
    pub fn parse(text: &str) -> Result<QuietSchedule, String> {
        let t = text.trim().to_ascii_lowercase();
        let (days_part, window) = match t.rsplit_once(' ') {
            Some((d, w)) => (d.trim(), w.trim()),
            None => ("", t.as_str()),
        };
        let (a, b) = window.split_once('-').ok_or("say the window like 22:00-06:30")?;
        let (from, to) = (hhmm(a.trim())?, hhmm(b.trim())?);
        if from == to {
            return Err("the window starts and ends at the same time".into());
        }
        let mut days = 0u8;
        if days_part.is_empty() {
            days = 0x7f;
        }
        for part in days_part.split(',').filter(|p| !p.is_empty()) {
            match part.split_once('-') {
                Some((x, y)) => {
                    let (i, j) = (DAYS.iter().position(|d| *d == x.trim()), DAYS.iter().position(|d| *d == y.trim()));
                    let (Some(mut i), Some(j)) = (i, j) else { return Err(format!("{part:?} is not a range of days like mon-fri")) };
                    loop {
                        days |= 1 << i;
                        if i == j {
                            break;
                        }
                        i = (i + 1) % 7;
                    }
                }
                None => days |= day_bit(part.trim())?,
            }
        }
        Ok(QuietSchedule { days, from, to, text: t })
    }

    /// Is `week_minute` (minutes since Sunday 00:00, local) inside the window? A window that crosses midnight belongs to the day it starts on.
    pub fn contains(&self, week_minute: u32) -> bool {
        let wm = week_minute % (7 * DAY_MIN);
        let (day, min) = (wm / DAY_MIN, wm % DAY_MIN);
        let on = |d: u32| self.days & (1 << (d % 7)) != 0;
        if self.from < self.to {
            on(day) && min >= self.from && min < self.to
        } else {
            (on(day) && min >= self.from) || (on(day + 6) && min < self.to)
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

#[derive(Default, Serialize, Deserialize)]
struct SchedFile {
    #[serde(default)]
    master: Option<(String, String)>,
    #[serde(default)]
    host: Option<String>,
}

/// What the hub keeps of the schedules (the file's content and what the schedule itself did last).
#[derive(Default)]
pub(super) struct SchedState {
    loaded: bool,
    master: Option<(QuietSchedule, QuietRule)>,
    host: Option<QuietSchedule>,
    master_last: Option<bool>,
    host_drained: bool,
    /// The last failure the timer wrote to the audit log (written again only when it changes).
    err: String,
}

fn rule_word(r: QuietRule) -> &'static str {
    match r {
        QuietRule::Finish => "finish",
        QuietRule::PauseRunning => "pause",
    }
}

impl Hub {
    fn sched_path(&self) -> PathBuf {
        self.fd().join("work").join("schedule.json")
    }

    /// Tests and the door: where the local time comes from (minutes since Sunday 00:00).
    pub fn set_work_wall(&self, f: Arc<dyn Fn() -> u32 + Send + Sync>) {
        *lock(&self.wboot.wall) = Some(f);
    }

    fn sched_load(&self, s: &mut SchedState) -> Result<(), String> {
        if s.loaded {
            return Ok(());
        }
        let file: SchedFile = match std::fs::read_to_string(self.sched_path()) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("the saved work schedule is damaged: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => SchedFile::default(),
            Err(e) => return Err(format!("could not read the saved work schedule: {e}")),
        };
        s.master = match file.master {
            Some((t, r)) => Some((QuietSchedule::parse(&t)?, if r == "pause" { QuietRule::PauseRunning } else { QuietRule::Finish })),
            None => None,
        };
        s.host = file.host.map(|t| QuietSchedule::parse(&t)).transpose()?;
        s.loaded = true;
        Ok(())
    }

    fn sched_save(&self, s: &SchedState) -> Result<(), String> {
        let file = SchedFile { master: s.master.as_ref().map(|(q, r)| (q.text().to_string(), rule_word(*r).to_string())), host: s.host.as_ref().map(|q| q.text().to_string()) };
        let p = self.sched_path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("could not make {}: {e}", d.display()))?;
        }
        write_private(&p, &serde_json::to_string(&file).map_err(|e| e.to_string())?)
    }

    /// The master's quiet hours by the clock. Only on the work master.
    pub fn work_schedule_set(&self, text: &str, rule: QuietRule) -> Result<String, String> {
        self.master_svc()?;
        let q = QuietSchedule::parse(text)?;
        {
            let mut s = lock(&self.wboot.sched);
            self.sched_load(&mut s)?;
            s.master = Some((q.clone(), rule));
            s.master_last = None;
            self.sched_save(&s)?;
        }
        self.audit("work.schedule", &format!("master={} rule={}", q.text(), rule_word(rule)));
        self.work_schedule_apply()?;
        self.work_schedule_words()
    }

    /// Quiet hours by the clock end. Quiet hours the schedule itself switched on are switched off with it.
    pub fn work_schedule_clear(&self) -> Result<String, String> {
        let was_on = {
            let mut s = lock(&self.wboot.sched);
            self.sched_load(&mut s)?;
            let on = s.master_last == Some(true);
            s.master = None;
            s.master_last = None;
            self.sched_save(&s)?;
            on
        };
        self.audit("work.schedule", "master=none");
        if was_on && self.is_work_master() {
            self.work_quiet_off()?;
        }
        self.work_schedule_words()
    }

    /// This computer's own quiet hours: it drains inside the window. `None` removes them (a drain the schedule made ends with it).
    pub fn work_host_quiet_set(&self, text: Option<&str>) -> Result<String, String> {
        let q = text.map(QuietSchedule::parse).transpose()?;
        let release = {
            let mut s = lock(&self.wboot.sched);
            self.sched_load(&mut s)?;
            s.host = q.clone();
            let release = q.is_none() && s.host_drained;
            if q.is_none() {
                s.host_drained = false;
            }
            self.sched_save(&s)?;
            release
        };
        self.audit("work.schedule", &format!("host={}", q.as_ref().map_or("none", QuietSchedule::text)));
        if release {
            self.work_host_drain(false)?;
        }
        self.work_schedule_apply()?;
        self.work_schedule_words()
    }

    /// Both schedules in words, and whether a clock is there to follow them.
    pub fn work_schedule_words(&self) -> Result<String, String> {
        let mut s = lock(&self.wboot.sched);
        self.sched_load(&mut s)?;
        Ok(self.sched_words(&s))
    }

    /// The same words for the Fleet page, which only looks: a schedule that was not read yet is read into a copy, so looking never decides that the saved file
    /// is the one to keep for good (the timer and the tools do that). Empty when the file cannot be read.
    pub fn work_schedule_peek(&self) -> String {
        let g = lock(&self.wboot.sched);
        if g.loaded {
            return self.sched_words(&g);
        }
        drop(g);
        let mut tmp = SchedState::default();
        if self.sched_load(&mut tmp).is_err() {
            return String::new();
        }
        self.sched_words(&tmp)
    }

    fn sched_words(&self, s: &SchedState) -> String {
        let m = match &s.master {
            Some((q, r)) => format!("Quiet hours on the master follow the clock: {} ({}).", q.text(), if *r == QuietRule::PauseRunning { "what runs is paused" } else { "what runs is finished" }),
            None => "No schedule for the master's quiet hours.".to_string(),
        };
        let h = match &s.host {
            Some(q) => format!("This computer drains by itself during {}.", q.text()),
            None => "This computer has no quiet hours of its own.".to_string(),
        };
        let clock = if lock(&self.wboot.wall).is_some() { "" } else { " No clock is set, so nothing follows these yet." };
        format!("{m} {h}{clock}")
    }

    /// The timer's pass: look at the clock; a failure is audited once per change, never swallowed.
    pub(super) fn work_schedule_step(&self) {
        let r = self.work_schedule_apply();
        let mut s = lock(&self.wboot.sched);
        match r {
            Ok(()) => s.err.clear(),
            Err(e) if s.err != e => {
                s.err = e.clone();
                drop(s);
                self.audit("work.schedule.failed", &clean(&e, 200));
            }
            Err(_) => {}
        }
    }

    /// One look at the clock: act at a window's edge. The master's timer calls this every pass; a test calls it after moving the clock.
    pub fn work_schedule_apply(&self) -> Result<(), String> {
        let Some(wall) = lock(&self.wboot.wall).clone() else { return Ok(()) };
        let wm = wall();
        let (master, host) = {
            let mut s = lock(&self.wboot.sched);
            self.sched_load(&mut s)?;
            (s.master.clone().map(|(q, r)| (q.contains(wm), r)), s.host.clone().map(|q| q.contains(wm)))
        };
        if let (Some((want, rule)), true) = (master, self.is_work_master()) {
            let last = lock(&self.wboot.sched).master_last;
            match (last, want) {
                (Some(a), b) if a == b => {}
                (None, false) => {}
                _ => {
                    if want {
                        self.work_limits_set(Some(rule), None)?;
                    } else {
                        self.work_quiet_off()?;
                    }
                    self.audit("work.schedule.edge", &format!("master quiet={}", if want { "on" } else { "off" }));
                }
            }
            lock(&self.wboot.sched).master_last = Some(want);
        }
        if let (Some(want), Ok(svc)) = (host, self.host_svc()) {
            let ours = lock(&self.wboot.sched).host_drained;
            if want && !ours && !svc.drain_state().draining {
                self.work_host_drain(true)?;
                lock(&self.wboot.sched).host_drained = true;
                self.audit("work.schedule.edge", "host drain=on");
            } else if !want && ours {
                self.work_host_drain(false)?;
                lock(&self.wboot.sched).host_drained = false;
                self.audit("work.schedule.edge", "host drain=off");
            }
        }
        Ok(())
    }
}
