//! The real ports of the `screen` Settings area (Display, Displays, Screen saver, Accessibility): the area crate's traits over the person's own files,
//! the machine's settings, the display hub and the touch map, with the same calls the old pages made. The panel writes the audit line of what the person
//! did; the adapter writes none of its own (the area's `Who::audit` goes to the audit log).

use iyakki_app_settings_screen::ports::{self as p, Access, Draft, DisplaysState, Monitor, Output, Saver, TouchLine, Who};
use iyakki_app_settings_screen::Ports;
use iyakki_shared::accessibility as acc;
use iyakki_shared::lockscreen::{self, LockConfig};
use iyakki_shared::screensaver::{self as ss, First, SaverConfig, Style};

use super::devices::SharedDevices;
use super::Env;
use crate::apps::devices::{DevTab, Target};
use crate::display::outputs::{hub, now_ms, DisplayConfig, Placement, Request};
use crate::memgate::{self, DisplayMode, Switch};

/// The four real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> Ports {
    Ports { display: Box::new(RealDisplay::new(env)), displays: Box::new(RealDisplays::new(env)), screensaver: Box::new(RealScreensaver { env: env.clone() }), access: Box::new(RealAccess { env: env.clone() }) }
}

macro_rules! who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn is_guest(&self) -> bool {
                self.env.guest
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

// ---- Display --------------------------------------------------------------------------------------------------------------------------

/// What one theme row stands for: a built-in theme, or a theme file of the person's.
struct ThemeRow {
    label: String,
    builtin: Option<crate::theme::ThemeId>,
    file: Option<String>,
    chosen: bool,
}

pub(crate) struct RealDisplay {
    env: Env,
    /// The Devices pane shared with the Sound area (F-SDK-642): one look at the hardware for both.
    pane: SharedDevices,
}

impl RealDisplay {
    pub(crate) fn new(env: &Env) -> RealDisplay {
        RealDisplay { env: env.clone(), pane: env.devices.clone() }
    }

    /// The pane this port reads (a test asks whether Sound has the very same one).
    #[cfg(test)]
    pub(crate) fn shared(&self) -> &SharedDevices {
        &self.pane
    }

    fn theme_rows(&self) -> Vec<ThemeRow> {
        let (dir, user) = (self.env.dir.as_path(), self.env.user.as_str());
        let custom = if crate::theme::is_custom() { crate::theme::load_choice(dir, user).and_then(|c| c.strip_prefix(iyakki_uikit::usertheme::CHOICE_PREFIX).map(String::from)) } else { None };
        let mut v: Vec<ThemeRow> = crate::theme::ALL.iter().map(|t| ThemeRow { label: t.name().to_string(), builtin: Some(*t), file: None, chosen: custom.is_none() && *t == crate::theme::current_id() }).collect();
        for (k, r) in iyakki_uikit::usertheme::available(dir, user).into_iter().filter(|(_, r)| r.is_ok()).take(6) {
            if let Ok(u) = r {
                v.push(ThemeRow { label: u.name, builtin: None, chosen: custom.as_deref() == Some(k.as_str()), file: Some(k) });
            }
        }
        v
    }

    fn backlight(&self) -> Option<(usize, i64)> {
        let rows = self.pane.with(|p| p.rows(DevTab::Display, self.pane.tick()));
        rows.iter().enumerate().find_map(|(i, r)| match (&r.target, r.slider) {
            (Target::Backlight(_), Some(s)) => Some((i, s.value)),
            _ => None,
        })
    }
}

who!(RealDisplay);

impl p::DisplayPort for RealDisplay {
    fn ui_levels(&self) -> Vec<String> {
        crate::uisize::LEVELS.iter().map(|(n, f)| format!("{n} {}%", (f * 100.0).round())).collect()
    }
    fn ui_level(&self) -> usize {
        crate::uisize::load(&self.env.dir, &self.env.user)
    }
    fn set_ui_level(&mut self, level: usize) -> Result<String, String> {
        let Some((name, f)) = crate::uisize::LEVELS.get(level) else { return Err("There is no such size.".into()) };
        crate::uisize::save(&self.env.dir, &self.env.user, level);
        crate::uisize::apply(Some(level));
        Ok(format!("Text and buttons: {name} ({}%).", (f * 100.0).round()))
    }
    fn themes(&self) -> Vec<(String, bool)> {
        self.theme_rows().into_iter().map(|t| (t.label, t.chosen)).collect()
    }
    fn set_theme(&mut self, index: usize) -> Result<String, String> {
        let rows = self.theme_rows();
        let Some(c) = rows.get(index) else { return Err("There is no theme under that number.".into()) };
        let (dir, user) = (self.env.dir.as_path(), self.env.user.as_str());
        match (&c.builtin, &c.file) {
            (Some(id), _) => {
                crate::theme::save(dir, user, *id);
                crate::theme::apply(Some(*id));
                Ok(format!("Theme: {}.", id.name()))
            }
            (None, Some(f)) => iyakki_uikit::usertheme::choose(dir, user, f).map(|name| format!("Theme: {name}.")).map_err(|e| format!("That theme cannot be used: {e}")),
            _ => Err("There is no theme under that number.".into()),
        }
    }
    fn brightness(&self) -> Option<i64> {
        self.backlight().map(|(_, v)| v)
    }
    fn set_brightness(&mut self, percent: i64) -> Result<String, String> {
        self.env.need_admin()?;
        let Some((at, _)) = self.backlight() else { return Err("This computer has no backlight to set.".into()) };
        match self.pane.with(|p| p.set_value(DevTab::Display, at, percent, self.pane.tick())) {
            Some(d) => d.result,
            None => Err("This computer has no backlight to set.".into()),
        }
    }
    fn screens_line(&self) -> String {
        let st = hub().status();
        let live: Vec<String> = st.outputs.iter().filter(|o| o.connected).map(|o| o.current.map_or(o.name.clone(), |(w, h)| format!("{} {w}x{h}", o.name))).collect();
        if !live.is_empty() {
            return format!("{} connected: {}.", live.len(), live.join(", "));
        }
        let rows = self.pane.with(|p| p.rows(DevTab::Display, self.pane.tick()));
        rows.iter().find(|r| r.target == Target::Nothing).map_or_else(|| "No screen was found.".to_string(), |r| format!("{}: {}", r.title, r.sub))
    }
    fn look_again(&mut self) -> String {
        self.pane.with(|p| p.invalidate());
        format!("Looking at the displays again: {}.", crate::display::look_again(&crate::display::drm_dir()))
    }
}

// ---- Displays -------------------------------------------------------------------------------------------------------------------------

fn sizes(modes: &[(u32, u32, u32)]) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = modes.iter().map(|m| (m.0, m.1)).collect();
    v.sort();
    v.dedup();
    v.sort_by_key(|s| std::cmp::Reverse(s.0 as u64 * s.1 as u64));
    v
}

fn placement_index(pl: Placement) -> usize {
    match pl {
        Placement::RightOf => 0,
        Placement::LeftOf => 1,
        Placement::Above => 2,
        Placement::Below => 3,
    }
}

fn placement_of_index(i: usize) -> Placement {
    match i {
        1 => Placement::LeftOf,
        2 => Placement::Above,
        3 => Placement::Below,
        _ => Placement::RightOf,
    }
}

pub(crate) struct RealDisplays {
    env: Env,
}

impl RealDisplays {
    pub(crate) fn new(env: &Env) -> RealDisplays {
        RealDisplays { env: env.clone() }
    }

    fn switch(&self) -> Switch {
        memgate::read_switch(&self.env.dir)
    }
}

who!(RealDisplays);

impl p::DisplaysPort for RealDisplays {
    fn state(&self) -> DisplaysState {
        let st = hub().status();
        let sw = self.switch();
        let live: Vec<_> = st.outputs.iter().filter(|o| o.connected).collect();
        let modes: Vec<DisplayMode> = live.iter().filter_map(|o| o.current.or(o.modes.first().map(|m| (m.0, m.1)))).map(|(w, h)| DisplayMode { w, h }).collect();
        let mem = memgate::read_mem_os(&*self.env.os);
        let allowed = memgate::features_with(sw, mem, &modes, &[]);
        let saved = crate::display::outputs::load(&self.env.dir, &self.env.user);
        let touch = crate::touchmap::shared();
        DisplaysState {
            kms: st.kms,
            why_not: st.why_not.clone(),
            outputs: st
                .outputs
                .iter()
                .map(|o| Output { name: o.name.clone(), connected: o.connected, current: o.current, modes: sizes(&o.modes), primary: o.primary, pos: o.pos, placement: placement_index(st.config.placement_of(&o.name)) })
                .collect(),
            trial_secs: st.trial_secs.map(|s| s as u32),
            mirror: st.config.mirror,
            notes: st.notes.clone(),
            features: match sw {
                Switch::Auto => 0,
                Switch::On => 1,
                Switch::Off => 2,
            },
            memory_line: memgate::memory_line(&allowed, mem),
            saved_size: if !st.kms && live.len() == 1 { saved.mode_of(&live[0].name) } else { None },
            touch: touch.lines().iter().map(|l| TouchLine { id: l.key.clone(), name: l.name.clone(), display: l.display.clone(), chosen: l.saved.is_some() }).collect(),
            calibrating: touch.calibrating().map(str::to_string),
        }
    }
    fn apply(&mut self, d: &Draft) -> Result<String, String> {
        self.env.need_admin()?;
        let st = hub().status();
        if !st.kms {
            return Err(format!("The shell does not drive the displays here: {}.", if st.why_not.is_empty() { "unknown".to_string() } else { st.why_not }));
        }
        let mut cfg: DisplayConfig = st.config.clone();
        for (name, size) in &d.sizes {
            cfg.set_mode(name, *size);
        }
        if d.primary.is_some() {
            cfg.primary = d.primary.clone();
        }
        for (name, at) in &d.placements {
            cfg.set_placement(name, placement_of_index(*at));
        }
        cfg.mirror = d.mirror;
        if cfg == st.config {
            return Ok("Nothing has changed.".into());
        }
        hub().request(Request::Apply(cfg));
        Ok("Trying the new settings: keep them within 15 seconds or they are undone.".into())
    }
    fn keep(&mut self) -> String {
        hub().request(Request::Keep);
        "Display settings kept.".into()
    }
    fn revert(&mut self) -> String {
        hub().request(Request::Revert);
        "Going back to the old display settings.".into()
    }
    fn identify(&mut self) -> String {
        hub().request(Request::Identify);
        if !hub().status().kms {
            // without the shell driving the displays there is only one picture; the number shows on it
            hub().identify(now_ms() + 3000);
        }
        "A number is shown on each display for three seconds.".into()
    }
    fn look_again(&mut self) -> String {
        format!("Looking at the displays again: {}.", crate::display::look_again(&crate::display::drm_dir()))
    }
    fn set_features(&mut self, index: usize) -> Result<String, String> {
        self.env.need_admin()?;
        let next = match index {
            0 => Switch::Auto,
            1 => Switch::On,
            2 => Switch::Off,
            _ => return Err("There is no such choice.".into()),
        };
        memgate::write_switch(&self.env.dir, next).map_err(|e| format!("The choice could not be saved: {e}"))?;
        Ok(format!("Screen features: {}.", next.label()))
    }
    fn save_single_size(&mut self, output: &str, size: (u32, u32)) -> Result<String, String> {
        self.env.need_admin()?;
        if self.switch() == Switch::Off {
            return Err("Screen features are switched off: change that, then keep the size again.".into());
        }
        let mut cfg = crate::display::outputs::load(&self.env.dir, &self.env.user);
        cfg.set_mode(output, size);
        crate::display::outputs::save(&self.env.dir, &self.env.user, &cfg).map_err(|e| format!("The size could not be saved: {e}."))?;
        if self.switch() != Switch::On {
            let _ = memgate::write_switch(&self.env.dir, Switch::On);
        }
        Ok(format!("{output} will use {}x{} the next time the shell starts driving it. Screen features is now Always on.", size.0, size.1))
    }
    fn monitors(&mut self) -> Vec<Monitor> {
        self.env.core.monitors().list().into_iter().map(|m| Monitor { id: m.id.unwrap_or(m.connector), label: m.label, percent: m.percent.map(u32::from), chosen: m.chosen }).collect()
    }
    /// F-SDK-7498 (D-1202-9): whether the core serves the monitors facet at all; a core that did not is not the same as no screen answering.
    fn monitors_served(&mut self) -> bool {
        self.env.core.monitors().served()
    }
    fn monitor_choose(&mut self, id: Option<&str>) -> Result<(), String> {
        self.env.need_admin()?;
        self.env.core.monitors().choose(id)
    }
    fn monitor_brightness(&mut self, percent: u32) -> Result<u32, String> {
        self.env.need_admin()?;
        self.env.core.monitors().set_brightness(percent.clamp(1, 100) as u8).map(u32::from)
    }
    fn touch_set(&mut self, id: &str, display: Option<&str>) -> Result<String, String> {
        self.env.need_admin()?;
        let mut m = crate::touchmap::shared();
        let Some(line) = m.lines().iter().find(|l| l.key == id).cloned() else { return Err("No touch screen was found.".into()) };
        m.set_choice(&line.key, display);
        Ok(match display {
            Some(d) => format!("Touch screen {}: shows on {d}.", line.name),
            None => format!("Touch screen {}: matched automatically.", line.name),
        })
    }
    fn touch_calibrate(&mut self, start: bool) -> String {
        let names: Vec<String> = hub().status().outputs.iter().filter(|o| o.connected).map(|o| o.name.clone()).collect();
        let mut m = crate::touchmap::shared();
        if !start || m.calibrating().is_some() {
            m.cancel_calibration();
            return "Touch calibration stopped.".into();
        }
        m.start_calibration(names, crate::touchmap::now_ms());
        "Touch the highlighted screen with the touch screen that belongs to it (Esc skips a display).".into()
    }
}

// ---- Screen saver ---------------------------------------------------------------------------------------------------------------------

fn to_saver(c: &SaverConfig) -> Saver {
    let at = |v: &[u32], x: u32| v.iter().position(|y| *y == x).unwrap_or(0);
    Saver {
        first: First::ALL.iter().position(|f| *f == c.first).unwrap_or(0),
        after: at(&ss::AFTER_CHOICES, c.after_min),
        then: at(&ss::THEN_CHOICES, c.then_off_min),
        style: Style::ALL.iter().position(|s| *s == c.style).unwrap_or(0),
        dim: at(&ss::DIM_CHOICES, c.dim_pct),
        battery_shorter: c.battery_shorter,
    }
}

fn from_saver(s: &Saver) -> SaverConfig {
    SaverConfig {
        first: First::ALL.get(s.first).copied().unwrap_or(First::Saver),
        after_min: ss::AFTER_CHOICES.get(s.after).copied().unwrap_or(10),
        then_off_min: ss::THEN_CHOICES.get(s.then).copied().unwrap_or(0),
        battery_shorter: s.battery_shorter,
        style: Style::ALL.get(s.style).copied().unwrap_or(Style::Logo),
        dim_pct: ss::DIM_CHOICES.get(s.dim).copied().unwrap_or(0),
    }
    .normalized()
}

pub(crate) struct RealScreensaver {
    env: Env,
}

who!(RealScreensaver);

impl p::ScreensaverPort for RealScreensaver {
    fn person(&self) -> Saver {
        to_saver(&if self.env.guest { SaverConfig::default() } else { SaverConfig::load(&self.env.dir, &self.env.user) })
    }
    fn save_person(&mut self, s: &Saver) -> Result<(), String> {
        if self.env.guest {
            return Err("Guests use the standard choices.".into());
        }
        from_saver(s).save(&self.env.dir, &self.env.user)
    }
    fn signin(&self) -> Saver {
        to_saver(&self.env.settings_get().screensaver_signin.0.clone().normalized())
    }
    fn save_signin(&mut self, s: &Saver) -> Result<(), String> {
        self.env.need_admin()?;
        let c = from_saver(s);
        self.env.settings_update(&mut |st| st.screensaver_signin = iyakki_shared::settings::SigninSaver(c.clone()))
    }
    fn auto_lock(&self) -> usize {
        if self.env.guest {
            return 0;
        }
        let m = LockConfig::load(&self.env.dir, &self.env.user).auto_min;
        lockscreen::AUTO_CHOICES.iter().position(|x| *x == m).unwrap_or(0)
    }
    fn set_auto_lock(&mut self, index: usize) -> Result<(), String> {
        if self.env.guest {
            return Err("Guests have no password to lock with.".into());
        }
        let Some(&m) = lockscreen::AUTO_CHOICES.get(index) else { return Err("There is no such choice.".into()) };
        LockConfig { auto_min: m }.save(&self.env.dir, &self.env.user)
    }
    fn lock_now(&mut self) {
        if !self.env.guest {
            lockscreen::request(&self.env.dir, &self.env.user);
        }
    }
    fn preview(&mut self) {
        ss::request(&self.env.dir, &self.env.user, ss::Request::Preview);
    }
}

// ---- Accessibility --------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAccess {
    env: Env,
}

who!(RealAccess);

impl p::AccessPort for RealAccess {
    fn get(&self) -> Access {
        let a = acc::load(&self.env.dir, &self.env.user);
        Access {
            screen_reader: a.screen_reader,
            speak_notices: a.speak_notices,
            high_contrast: acc::high_contrast(&self.env.dir, &self.env.user),
            large_pointer: a.large_pointer,
            big_ring: a.big_ring,
            reduce_motion: a.reduce_motion,
            sticky_keys: a.sticky_keys,
            typing_echo: a.typing_echo,
            braille: a.braille,
            braille_contracted: a.braille_contracted,
            slow_keys: acc::SLOW_CHOICES.iter().position(|c| *c == a.slow_keys_ms).unwrap_or(0),
        }
    }
    fn save(&mut self, a: &Access) -> Result<(), String> {
        let (dir, user) = (self.env.dir.as_path(), self.env.user.as_str());
        let mut cur = acc::load(dir, user);
        cur.screen_reader = a.screen_reader;
        cur.speak_notices = a.speak_notices;
        cur.large_pointer = a.large_pointer;
        cur.big_ring = a.big_ring;
        cur.reduce_motion = a.reduce_motion;
        cur.sticky_keys = a.sticky_keys;
        cur.typing_echo = a.typing_echo;
        cur.braille = a.braille;
        cur.braille_contracted = a.braille_contracted;
        cur.slow_keys_ms = acc::SLOW_CHOICES.get(a.slow_keys).copied().unwrap_or(0);
        acc::save(dir, user, &cur)?;
        if a.high_contrast != acc::high_contrast(dir, user) {
            acc::set_high_contrast(dir, user, a.high_contrast)?;
            crate::theme::apply_for(dir, user);
        }
        Ok(())
    }
    fn voice_ready(&self) -> bool {
        self.env.access.voice_ready()
    }
    fn speak_test(&mut self) -> Result<(), String> {
        self.env.access.speak_test("This is the screen reader voice. If you can hear this, the reader can speak.")
    }
    fn braille_status(&self) -> String {
        self.env.access.braille_status()
    }
    fn text_size(&self) -> (usize, Vec<String>) {
        (crate::uisize::load(&self.env.dir, &self.env.user), crate::uisize::LEVELS.iter().map(|(n, f)| format!("{n} {}%", (f * 100.0).round())).collect())
    }
    fn set_text_size(&mut self, level: usize) -> Result<String, String> {
        let Some((name, f)) = crate::uisize::LEVELS.get(level) else { return Err("There is no such size.".into()) };
        crate::uisize::save(&self.env.dir, &self.env.user, level);
        crate::uisize::apply(Some(level));
        Ok(format!("Text and buttons: {name} ({}%).", (f * 100.0).round()))
    }
}
