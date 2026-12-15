//! Calendar built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host: the month, a day's
//! agenda from the (scripted) core's calendar, a new event typed in the tile and kept through the core, the clock tab. The core here is a
//! scripted `ServiceBackend` over the in-memory calendar: the real core has no `calendar` namespace yet (that is the finding). The test builds
//! the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_app_calendar::port::{CalendarPort, MemCalendar, Repeat};
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

fn target_installed() -> bool {
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    sysroot.is_some_and(|s| PathBuf::from(s).join("lib/rustlib/wasm32-unknown-unknown/lib").is_dir())
}

/// The wasm module, built once per test program: tests run in parallel threads of one process, and each building into the same folder and then
/// removing it took the folder from the ones still building (gate 2026-12-15: "the wasm file: No such file").
fn build_once() -> Option<Vec<u8>> {
    static WASM: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new(); // flaky-ok: the module is built once per test program and only read afterwards
    WASM.get_or_init(build_once_inner).clone()
}

fn build_once_inner() -> Option<Vec<u8>> {
    if !target_installed() {
        eprintln!("skipped: the wasm32-unknown-unknown target is not installed");
        return None;
    }
    let (dir, own) = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(d) => (PathBuf::from(d), false),
        None => (std::env::temp_dir().join(format!("iyakki-app-calendar-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-calendar", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_calendar.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: the calendar namespace over the in-memory calendar, and the dock. It records every call.
struct Core {
    cal: Mutex<MemCalendar>,
    log: Mutex<Vec<String>>,
}

fn occ(o: &iyakki_app_calendar::port::Occurrence) -> Value {
    json!({"id": o.id, "title": o.title, "start": o.start, "end": o.end, "all_day": o.all_day, "repeat": o.repeat.label(), "notes": o.notes, "by": o.by, "remind": o.remind})
}

fn alarm(a: &iyakki_app_calendar::port::Alarm) -> Value {
    json!({"id": a.id, "label": a.label, "hour": a.hour, "minute": a.minute, "days": a.days, "enabled": a.enabled, "by": a.by})
}

fn alarm_occ(a: &iyakki_app_calendar::port::AlarmOccurrence) -> Value {
    json!({"id": a.id, "label": a.label, "at": a.at, "days": a.days, "enabled": a.enabled})
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        if d == "dock" {
            return Ok("{}".into());
        }
        if d != "calendar" {
            return Err("no such call".into());
        }
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let i = |k: &str| a[k].as_i64().unwrap_or(0);
        let st = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let mut c = self.cal.lock().unwrap();
        let v = match m {
            "now" => json!(c.now_unix()),
            "local" => {
                let l = c.local(i("t"));
                json!({"year": l.year, "month": l.month, "day": l.day, "hour": l.hour, "minute": l.minute, "second": l.second, "weekday": l.weekday, "offset": l.offset, "abbrev": l.abbrev})
            }
            "local_to_unix" => json!(c.local_to_unix(i("y"), i("m") as u32, i("d") as u32, i("hh") as u32, i("mm") as u32, i("ss") as u32)),
            "events_in" => Value::Array(c.events_in(i("from"), i("to")).iter().map(occ).collect()),
            "alarms_in" => Value::Array(c.alarms_in(i("from"), i("to")).iter().map(alarm_occ).collect()),
            "add_event" => {
                let repeat = Repeat::ALL.iter().copied().find(|r| r.label() == st("repeat")).unwrap_or(Repeat::None);
                let e = c.add_event(&st("title"), i("start"), i("minutes") as u32, a["all_day"].as_bool().unwrap_or(false), repeat, &st("notes"), a["remind"].as_u64().map(|r| r as u32))?;
                json!({"title": e.title, "start": e.start})
            }
            "remove_event" => {
                c.remove_event(&st("id"))?;
                json!({})
            }
            "alarms" => Value::Array(c.alarms().iter().map(alarm).collect()),
            "add_alarm" => alarm(&c.add_alarm(&st("label"), i("hour") as u32, i("minute") as u32, i("days") as u8)?),
            "remove_alarm" => {
                c.remove_alarm(&st("id"))?;
                json!({})
            }
            "set_alarm_enabled" => {
                c.set_alarm_enabled(&st("id"), a["on"].as_bool().unwrap_or(false))?;
                json!({})
            }
            "next_alarm" => c.next_alarm().map_or(Value::Null, |x| alarm_occ(&x)),
            "audit" => {
                c.audit(&st("action"), &st("subject"));
                json!({})
            }
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn core() -> Arc<Core> {
    // 2026-11-26 10:15:30 UTC
    let now = iyakki_app_calendar::port::days_from_civil(2026, 11, 26) * 86_400 + 10 * 3600 + 15 * 60 + 30;
    let mut cal = MemCalendar::at(now);
    let t = |h: i64, m: i64| iyakki_app_calendar::port::days_from_civil(2026, 11, 26) * 86_400 + h * 3600 + m * 60;
    cal.put_event("Standup", t(9, 30), 15, false, Repeat::Daily, "", "user", Some(5));
    cal.put_event("Dentist", t(16, 0), 45, false, Repeat::None, "", "assistant", None);
    cal.put_alarm("Take medicine", 20, 0, 0x7f, "assistant");
    Arc::new(Core { cal: Mutex::new(cal), log: Mutex::new(vec![]) })
}

/// What a month view needs: the default budgets (5 M instructions an event, 10 M a frame, 256 host calls, 100 ms) stop it (see the first test).
fn generous() -> Budgets {
    Budgets { init_fuel: 4_000_000_000, event_fuel: 4_000_000_000, frame_fuel: 4_000_000_000, wall: std::time::Duration::from_secs(20), max_memory: 64 * 1024 * 1024, max_host_calls: 100_000 }
}

fn runner_with(wasm: &[u8], core: &Arc<Core>, b: Budgets) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("calendar", &["calendar", "dock"]), b, Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r
}

fn runner(wasm: &[u8], core: &Arc<Core>) -> TileRunner {
    runner_with(wasm, core, generous())
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

/// The finding: with the host's default budgets a month view is stopped for computing time (the first event). The SDK display list of a
/// busy screen needs more than a tile gets today; the numbers it needs are printed.
#[test]
fn the_default_tile_budgets_stop_a_month_view_and_say_so() {
    let Some(wasm) = build_once() else { return };
    let core = core();
    let init = TileRunner::load(&wasm, TileManifest::new("calendar", &["calendar", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7);
    let outcome = init.and_then(|mut r| {
        r.init(480, 740, 100, THEME)?;
        r.event(&[Event::Tick { dt_ms: 100 }])?;
        r.frame().map(|_| ())
    });
    eprintln!("default budgets: {:?}", outcome.as_ref().err().map(|e| e.to_string()));
    assert!(outcome.is_err(), "the default budgets are too small for a month view; if this passes the host was made bigger: remove this test");
    let started = std::time::Instant::now();
    let mut r = runner(&wasm, &core);
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let f = r.frame().unwrap();
    eprintln!("generous budgets: init + event + frame in {:?}, {} drawing operations, {} calls to the core", started.elapsed(), f.ops.len(), core.log.lock().unwrap().len());
}

#[test]
fn calendar_as_a_real_wasm_tile_shows_the_core_calendar_adds_an_event_through_it_and_switches_to_the_clock() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = core();
    let mut w = runner(&wasm, &core);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.starts_with("November")), "the month of the core's clock: {t:?}");
    assert!(t.iter().any(|x| x == "Standup") && t.iter().any(|x| x == "Dentist"), "the day's plan from the core's calendar: {t:?}");
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("calendar.events_in")), "the events were asked of the core");
    // N opens the form, a title is typed, Enter walks the fields and the last one saves through the core
    w.event(&[Event::Key { code: 110, mods: 0, down: true }]).unwrap();
    w.event(&[Event::TextInput { text: "Tile lunch".into() }]).unwrap();
    for _ in 0..7 {
        w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    }
    assert!(core.cal.lock().unwrap().events.iter().any(|e| e.title == "Tile lunch"), "{:?}", core.log.lock().unwrap().iter().filter(|l| l.contains("add_event")).collect::<Vec<_>>());
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("calendar.audit") && l.contains("calendar.add")), "the core is told for its audit log");
    // Tab goes to the clock: the time of the core's clock
    w.event(&[Event::Key { code: 9, mods: 0, down: true }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x == "10:15:30"), "the clock shows the core's time: {t:?}");
}
