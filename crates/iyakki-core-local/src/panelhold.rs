//! The panel's backlight held by the core for the screen saver's dim and screen-off stages (F-SDK-2330). It used to live in the shell program, which wrote
//! `/sys/class/backlight/*/brightness` itself; now the core does it (`iyakki_core_api::HostFacts::panel_hold`) and the program only says "dim", "off" or "back".
//!
//! Rules that keep a dark screen from ever being a trap:
//!
//! * the exact brightness before we touched it is written to a small file (`/run/iyakki/backlight-restore`, RAM only) *before* the
//!   backlight is changed; a program that crashed and was restarted puts it back at its first heartbeat ([`restore_leftover`]);
//! * a screen that starts on a panel whose backlight is 0 raises it ([`ensure_visible`]): nobody chooses a dark panel on purpose
//!   (the brightness keys stop at the lowest step), and a warm reboot after a crash can keep the register at 0;
//! * waking restores the backlight first, then the framebuffer is unblanked, and only then is the scene drawn.
//!
//! Everything takes the `/sys` folder and the restore file as arguments, so the tests run on fake folders.

use crate::backlight::{panel_backlights, read_u32, write_value, Light};
use std::path::{Path, PathBuf};

/// Where the previous brightness is kept while the panel is dimmed or off (a RAM folder: nothing is written to a drive).
pub const RESTORE_FILE: &str = "/run/iyakki/backlight-restore";

/// What was changed: a backlight folder and the value it had.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    dir: PathBuf,
    value: u32,
}

/// The backlight of the machine's panel, with the memory of what it was.
pub struct Panel {
    sys: PathBuf,
    restore_file: PathBuf,
    held: Vec<Held>,
}

impl Panel {
    pub fn new(sys: &Path, restore_file: &Path) -> Panel {
        Panel { sys: sys.to_path_buf(), restore_file: restore_file.to_path_buf(), held: Vec::new() }
    }

    /// The machine's real folders.
    pub fn real() -> Panel {
        Panel::new(Path::new("/sys"), Path::new(RESTORE_FILE))
    }

    /// Whether this machine has a backlight to dim (a desktop monitor has none).
    pub fn has_backlight(&self) -> bool {
        !panel_backlights(&self.sys).is_empty()
    }

    /// Whether the backlight is changed right now.
    pub fn is_changed(&self) -> bool {
        !self.held.is_empty()
    }

    fn write_restore_file(&self) {
        let mut text = String::new();
        for h in &self.held {
            text.push_str(&format!("{} {}\n", h.dir.display(), h.value));
        }
        if let Some(parent) = self.restore_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = self.restore_file.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.restore_file);
        }
    }

    /// Remember what the lights are now (once, before the first change).
    fn remember(&mut self) -> bool {
        if self.is_changed() {
            return true;
        }
        let lights: Vec<Light> = panel_backlights(&self.sys);
        // a panel that is already dark has nothing to dim or to restore
        self.held = lights.into_iter().filter(|l| l.value > 0).map(|l| Held { dir: l.dir, value: l.value }).collect();
        self.write_restore_file();
        self.is_changed()
    }

    /// Dim to `pct` percent of what it was (never below the lowest visible step, never above what it was).
    pub fn dim(&mut self, pct: u32) -> bool {
        if !self.remember() {
            return false;
        }
        let pct = pct.min(100);
        for h in &self.held {
            let max = read_u32(&h.dir.join("max_brightness")).unwrap_or(h.value).max(1);
            let target = (u64::from(h.value) * u64::from(pct) / 100) as u32;
            let floor = (max / 50).max(1).min(h.value);
            write_value(&h.dir, target.max(floor).min(h.value));
        }
        true
    }

    /// Backlight to 0.
    pub fn off(&mut self) -> bool {
        if !self.remember() {
            return false;
        }
        for h in &self.held {
            write_value(&h.dir, 0);
        }
        true
    }

    /// Put every backlight back exactly where it was and forget the restore file.
    pub fn restore(&mut self) {
        for h in self.held.drain(..) {
            write_value(&h.dir, h.value);
        }
        let _ = std::fs::remove_file(&self.restore_file);
    }
}

/// A shell that crashed while the screen was dimmed or off left the file behind: put the brightness back and remove it.
/// Returns how many backlights were restored.
pub fn restore_leftover(restore_file: &Path) -> usize {
    let Ok(text) = std::fs::read_to_string(restore_file) else { return 0 };
    let mut n = 0;
    for line in text.lines() {
        let Some((dir, value)) = line.rsplit_once(' ') else { continue };
        let (dir, Ok(value)) = (Path::new(dir), value.trim().parse::<u32>()) else { continue };
        // only a backlight folder: the file is in a RAM folder, but it is never trusted to point anywhere else
        if dir.join("max_brightness").is_file() && dir.join("brightness").is_file() && write_value(dir, value) {
            n += 1;
        }
    }
    let _ = std::fs::remove_file(restore_file);
    n
}

/// A panel that is at 0 when the shell starts is raised to about 60 % of its maximum. Returns whether one was raised.
pub fn ensure_visible(sys: &Path) -> bool {
    let mut raised = false;
    for l in panel_backlights(sys) {
        if l.value == 0 {
            let v = ((u64::from(l.max) * 60 / 100) as u32).max(1).min(l.max);
            raised |= write_value(&l.dir, v);
        }
    }
    raised
}

/// The panels the core holds, one per `/sys` folder (one in the real core; a test makes its own folder): the old value stays here between a call that dims
/// and the call that puts it back.
static PANELS: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Panel>> = std::sync::Mutex::new(std::collections::BTreeMap::new()); // flaky-ok: keyed by the folder, so tests with their own made-up folders never share an entry

/// One call of the program (`HostFacts::panel_hold`): `op` on the panel of `sys`, with the old value kept in `restore_file`.
pub fn hold(sys: &Path, restore_file: &Path, op: iyakki_core_api::PanelOp) -> iyakki_core_api::PanelState {
    use iyakki_core_api::PanelOp;
    let mut all = PANELS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let panel = all.entry(sys.to_path_buf()).or_insert_with(|| Panel::new(sys, restore_file));
    let acted = match op {
        PanelOp::Prepare => {
            // what an earlier run left on file goes back first (the file of this core, never a path the program names), then a dark panel is raised
            let n = restore_leftover(restore_file);
            let up = ensure_visible(sys);
            n > 0 || up
        }
        PanelOp::Dim(pct) => panel.dim(u32::from(pct)),
        PanelOp::Off => panel.off(),
        PanelOp::Restore => {
            let was = panel.is_changed();
            panel.restore();
            was
        }
    };
    iyakki_core_api::PanelState { has_backlight: panel.has_backlight(), held: panel.is_changed(), acted }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_sys(tag: &str, value: u32, max: u32) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("iyakki-panel-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let bl = d.join("class/backlight/intel_backlight");
        std::fs::create_dir_all(&bl).expect("dir");
        std::fs::write(bl.join("brightness"), value.to_string()).expect("write");
        std::fs::write(bl.join("max_brightness"), max.to_string()).expect("write");
        (d.clone(), d.join("run/iyakki/backlight-restore"))
    }

    fn now(sys: &Path) -> u32 {
        read_u32(&sys.join("class/backlight/intel_backlight/brightness")).expect("brightness")
    }

    #[test]
    fn dimming_and_switching_off_remember_the_exact_value_and_waking_restores_it() {
        let (sys, file) = fake_sys("exact", 777, 1000);
        let mut p = Panel::new(&sys, &file);
        assert!(p.has_backlight());
        assert!(p.dim(25));
        assert_eq!(now(&sys), 194, "a quarter of 777");
        assert!(file.is_file(), "the old value is on file before anything else can go wrong");
        assert!(p.off());
        assert_eq!(now(&sys), 0);
        let on_file = std::fs::read_to_string(&file).expect("file");
        assert!(on_file.trim_end().ends_with(" 777"), "{on_file}: the value before the first change, not the dimmed one");
        p.restore();
        assert_eq!(now(&sys), 777, "exactly what it was");
        assert!(!file.exists() && !p.is_changed());
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn dimming_never_goes_below_the_lowest_step_or_above_the_old_value() {
        let (sys, file) = fake_sys("floor", 30, 1000);
        let mut p = Panel::new(&sys, &file);
        p.dim(10);
        assert_eq!(now(&sys), 20, "the lowest visible step (2 % of the maximum), not 3");
        p.restore();
        let (sys2, file2) = fake_sys("floor2", 10, 1000);
        let mut p2 = Panel::new(&sys2, &file2);
        p2.dim(50);
        assert!(now(&sys2) <= 10 && now(&sys2) >= 1, "already below the step: never raised above what it was");
        p2.restore();
        assert_eq!(now(&sys2), 10);
        let _ = (std::fs::remove_dir_all(&sys), std::fs::remove_dir_all(&sys2));
    }

    #[test]
    fn a_crash_while_off_is_repaired_by_the_restarted_shell_from_the_file() {
        let (sys, file) = fake_sys("crash", 640, 1000);
        {
            let mut p = Panel::new(&sys, &file);
            p.off();
            // the process dies here: no restore, the Panel is simply gone
        }
        assert_eq!(now(&sys), 0);
        assert!(file.is_file());
        assert_eq!(restore_leftover(&file), 1);
        assert_eq!(now(&sys), 640);
        assert!(!file.exists(), "used once");
        assert_eq!(restore_leftover(&file), 0, "nothing left to do");
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn a_restore_file_never_writes_anywhere_but_into_a_backlight_folder() {
        let (sys, file) = fake_sys("trust", 500, 1000);
        let victim = sys.join("victim");
        std::fs::create_dir_all(&victim).expect("dir");
        std::fs::write(victim.join("brightness"), "keep").expect("write");
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(&file, format!("{} 9\n{}/class/backlight/intel_backlight 321\nnonsense\n", victim.display(), sys.display())).expect("write");
        assert_eq!(restore_leftover(&file), 1);
        assert_eq!(std::fs::read_to_string(victim.join("brightness")).expect("read"), "keep");
        assert_eq!(now(&sys), 321);
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn a_shell_that_starts_on_a_dark_panel_raises_it() {
        let (sys, _) = fake_sys("dark", 0, 1000);
        assert!(ensure_visible(&sys));
        assert_eq!(now(&sys), 600);
        assert!(!ensure_visible(&sys), "a lit panel is left alone");
        assert_eq!(now(&sys), 600);
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn a_machine_without_a_backlight_changes_nothing_and_a_dark_panel_is_not_remembered() {
        let sys = std::env::temp_dir().join(format!("iyakki-panel-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        std::fs::create_dir_all(&sys).expect("dir");
        let mut p = Panel::new(&sys, &sys.join("restore"));
        assert!(!p.has_backlight() && !p.dim(50) && !p.off());
        p.restore();
        let (sys2, file2) = fake_sys("already-dark", 0, 100);
        let mut p2 = Panel::new(&sys2, &file2);
        assert!(!p2.off(), "already 0: nothing to switch off or bring back");
        let _ = (std::fs::remove_dir_all(&sys), std::fs::remove_dir_all(&sys2));
    }

    #[test]
    fn the_core_keeps_the_old_value_between_calls_and_puts_it_back_exactly() {
        use iyakki_core_api::PanelOp;
        let (sys, file) = fake_sys("hold-exact", 777, 1000);
        let s = hold(&sys, &file, PanelOp::Dim(25));
        assert!(s.has_backlight && s.held && s.acted, "{s:?}");
        assert_eq!(now(&sys), 194);
        assert!(file.is_file(), "the old value is on file before anything else can go wrong");
        let s = hold(&sys, &file, PanelOp::Off);
        assert!(s.acted && now(&sys) == 0);
        let s = hold(&sys, &file, PanelOp::Restore);
        assert!(s.acted && !s.held, "{s:?}");
        assert_eq!(now(&sys), 777, "exactly what it was, from a later call");
        assert!(!file.exists());
        let s = hold(&sys, &file, PanelOp::Restore);
        assert!(!s.acted, "nothing to put back the second time: {s:?}");
        let _ = std::fs::remove_dir_all(&sys);
    }

    #[test]
    fn a_start_puts_back_what_a_dead_run_left_and_raises_a_dark_panel() {
        use iyakki_core_api::PanelOp;
        let (sys, file) = fake_sys("hold-prepare", 640, 1000);
        {
            let mut p = Panel::new(&sys, &file);
            p.off();
        }
        assert_eq!(now(&sys), 0);
        let s = hold(&sys, &file, PanelOp::Prepare);
        assert!(s.acted, "{s:?}");
        assert_eq!(now(&sys), 640, "the file's value is back");
        let (sys2, file2) = fake_sys("hold-dark", 0, 1000);
        assert!(hold(&sys2, &file2, PanelOp::Prepare).acted);
        assert_eq!(now(&sys2), 600);
        assert!(!hold(&sys2, &file2, PanelOp::Prepare).acted, "a lit panel is left alone");
        let _ = (std::fs::remove_dir_all(&sys), std::fs::remove_dir_all(&sys2));
    }

    #[test]
    fn a_machine_without_a_backlight_says_so_and_changes_nothing() {
        use iyakki_core_api::PanelOp;
        let sys = std::env::temp_dir().join(format!("iyakki-hold-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        std::fs::create_dir_all(&sys).expect("dir");
        let s = hold(&sys, &sys.join("restore"), PanelOp::Dim(50));
        assert!(!s.has_backlight && !s.held && !s.acted, "{s:?}");
        assert!(!hold(&sys, &sys.join("restore"), PanelOp::Off).acted);
        let _ = std::fs::remove_dir_all(&sys);
    }
}
