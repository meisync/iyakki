//! The machine's own facts, the cloud mode and the braille display, served over the core's socket (F-SDK-723 part 2, D-SPLIT-10-FACETS): the `Core`
//! facets `host`, `cloud` and `braille` as the objects `CoreHost`, `CoreCloud` and `CoreBraille`.
//!
//! * Who: none of these calls names an account (they are about the machine), so each needs somebody signed in on the connection (`served_login::bound`),
//!   and the audit line of a change names that person. The program never says who it is.
//! * `host`: the facts are read by the core from ITS OWN `/proc` and `/sys`. The roots a page passes (`SysRoots`, a made-up tree in a test) are
//!   ignored on the wire: the program never makes the core read a folder of its choosing. The list of processes, who talks on the network and the
//!   signal (stop or kill) are the System app's: the person's policy must hold `App::System`, and a signal is a line of the audit log.
//! * `cloud`: the decision of cloud mode is the core's (setting, boot parameter, hardware); the program asks and shows.
//! * `braille`: the display is a device the core opens. Opening is audited with the person; the cells and the keys cross as plain data.

use std::sync::{Arc, Mutex};

use iyakki_core_api::sysinfo::{CpuTimes, DiskCounters, Memory, NetCounters, NetUse, Proc, SysRoots};
use iyakki_core_api::{BrailleCells, BrailleKey, BrailleLink, CloudModes, Core, HostFacts};
use iyakki_sec::policy::App;
use iyakki_shared::gitkeys::AuditFn;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::served_ui_state::Link;
use crate::{de, ser, Obj, Registry, Rpc};

// ---------------------------------------------------------------------------------------------------------------- wire types

#[derive(Serialize, Deserialize)]
struct WMem {
    total: u64,
    available: u64,
    swap_total: u64,
    swap_free: u64,
}

#[derive(Serialize, Deserialize)]
struct WProc {
    pid: u32,
    ppid: u32,
    uid: u32,
    user: String,
    name: String,
    cmd: String,
    state: char,
    threads: u32,
    ticks: u64,
    rss: u64,
    start_ticks: u64,
    cgroup: String,
}

#[derive(Serialize, Deserialize)]
struct WNetUse {
    connections: u32,
    listening: u32,
    udp: u32,
    bytes: Option<(u64, u64)>,
}

impl From<Memory> for WMem {
    fn from(m: Memory) -> Self {
        WMem { total: m.total, available: m.available, swap_total: m.swap_total, swap_free: m.swap_free }
    }
}
impl From<WMem> for Memory {
    fn from(m: WMem) -> Self {
        Memory { total: m.total, available: m.available, swap_total: m.swap_total, swap_free: m.swap_free }
    }
}
impl From<Proc> for WProc {
    fn from(p: Proc) -> Self {
        WProc { pid: p.pid, ppid: p.ppid, uid: p.uid, user: p.user, name: p.name, cmd: p.cmd, state: p.state, threads: p.threads, ticks: p.ticks, rss: p.rss, start_ticks: p.start_ticks, cgroup: p.cgroup }
    }
}
impl From<WProc> for Proc {
    fn from(p: WProc) -> Self {
        Proc { pid: p.pid, ppid: p.ppid, uid: p.uid, user: p.user, name: p.name, cmd: p.cmd, state: p.state, threads: p.threads, ticks: p.ticks, rss: p.rss, start_ticks: p.start_ticks, cgroup: p.cgroup }
    }
}
impl From<NetUse> for WNetUse {
    fn from(n: NetUse) -> Self {
        WNetUse { connections: n.connections, listening: n.listening, udp: n.udp, bytes: n.bytes }
    }
}
impl From<WNetUse> for NetUse {
    fn from(n: WNetUse) -> Self {
        NetUse { connections: n.connections, listening: n.listening, udp: n.udp, bytes: n.bytes }
    }
}

// ---------------------------------------------------------------------------------------------------------------- host facts

/// The core's machine facts as the object `CoreHost`; `audit` gets a line for each signal.
pub fn serve_core_host(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(HostObj { core, audit }))
}

struct HostObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl HostObj {
    /// The roots of the core itself: what a page names is never read.
    fn roots(_h: &dyn HostFacts) -> SysRoots {
        SysRoots::real()
    }

    /// A call that reads the devices: somebody must be signed in on the connection (the core's reading of who, never the program's).
    fn signed_in(&self, who: Option<String>) -> Result<String, String> {
        who.ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))
    }

    /// A call that changes a device: the signed-in person must be an administrator (may manage the settings), read from the core's accounts.
    fn admin_person(&self, reg: &Registry<'_>, who: Option<String>, what: &str) -> Result<String, String> {
        let who = self.signed_in(who)?;
        if !reg.admin_of(&who)? {
            (self.audit)("host.refused", &format!("{who} asked to {what} and is not an administrator"));
            return Err(format!("{NOT_SERVED}: only an administrator may {what}"));
        }
        Ok(who)
    }

    /// A physical key, a Touch Bar slider or the dim of the screen at the machine (D-DEVICEKEYS-01): on the program of the machine's own screen it works for
    /// whoever is signed in there, an administrator or not; with `sign_in_ok` also at the sign-in screen (nobody signed in). Over any other connection the
    /// administrator rule holds as before. The core reads the connection from its transport, never from the program.
    fn key_person(&self, reg: &Registry<'_>, who: Option<String>, what: &str, sign_in_ok: bool) -> Result<String, String> {
        if !reg.on_screen() {
            return self.admin_person(reg, who, what);
        }
        match who {
            Some(w) => Ok(w),
            None if sign_in_ok => Ok("nobody signed in".to_string()),
            None => {
                (self.audit)("host.refused", &format!("nobody signed in asked to {what} at the sign-in screen"));
                Err(format!("{NOT_SERVED}: {what} needs somebody signed in"))
            }
        }
    }

    /// The System app's calls: the signed-in person's policy must hold the app (the core's reading of the account, never the program's).
    fn system_person(&self, reg: &Registry<'_>, who: Option<String>) -> Result<String, String> {
        let who = who.ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
        if !reg.policy_of(&who)?.allows_app(App::System) {
            return Err(format!("{NOT_SERVED}: {who} may not use the System app, so the list of programs and the signals are not for this account"));
        }
        Ok(who)
    }
}

impl Served for HostObj {
    fn iface(&self) -> &'static str {
        "CoreHost"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        // every call about the machine needs somebody signed in on the connection, except the keys of the screen at the machine: the sign-in screen dims,
        // blanks and has brightness keys too, so those calls reach their own rule with nobody bound (D-DEVICEKEYS-01, `key_person`)
        let who = if matches!(method, "panel_hold" | "backlight_step" | "backlight_set" | "radio_toggle") { crate::served_login::bound(reg).ok().flatten() } else { crate::served_login::bound(reg)? };
        let h = self.core.host();
        let r = Self::roots(h);
        match method {
            "cmdline" => ser(&h.cmdline()),
            "memory" => ser(&WMem::from(h.memory())),
            "product_name" => ser(&h.product_name()),
            "uptime_secs" => ser(&h.uptime_secs()),
            "self_owner" => ser(&h.self_owner()),
            "shared_memory_dir" => ser(&h.shared_memory_dir()),
            "cpu_times" => ser(&{
                let c = h.cpu_times(&r);
                (c.busy, c.total)
            }),
            "cpu_count" => ser(&h.cpu_count(&r)),
            "memory_of" => ser(&WMem::from(h.memory_of(&r))),
            "load_average" => ser(&h.load_average(&r)),
            "uptime_of" => ser(&h.uptime_of(&r)),
            "hottest_temp" => ser(&h.hottest_temp(&r)),
            "net_counters" => ser(&h.net_counters(&r).into_iter().map(|n| (n.iface, n.rx, n.tx)).collect::<Vec<_>>()),
            "disk_counters" => ser(&h.disk_counters(&r).into_iter().map(|d| (d.disk, d.read, d.written)).collect::<Vec<_>>()),
            // F-SDK-1300 / F-SDK-1301: facts the pages used to read from files themselves; the core reads, the program is told
            "release_text" => ser(&h.release_text()),
            "av_bridge_map" => ser(&h.av_bridge_map()),
            "t2_mic_hidden" => ser(&h.t2_mic_hidden()),
            "camera_firmware_hardware" => ser(&h.camera_firmware_hardware()),
            "firmware_pack_present" => de::<(String,)>(a).and_then(|(id,)| ser(&h.firmware_pack_present(&id))),
            "family_usage" => de::<(u32,)>(a).and_then(|(pid,)| {
                let who = who.ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
                if !reg.policy_of(&who)?.allows_app(App::LinuxWin) {
                    return Err(format!("{NOT_SERVED}: {who} may not use Linux windows, so the use of their programs is not for this account"));
                }
                ser(&h.family_usage(pid))
            }),
            "processes" => {
                self.system_person(reg, who)?;
                ser(&h.processes(&r).into_iter().map(WProc::from).collect::<Vec<_>>())
            }
            "net_use" => de::<(Vec<u32>,)>(a).and_then(|(pids,)| {
                self.system_person(reg, who)?;
                ser(&h.net_use(&r, &pids).into_iter().map(|(p, n)| (p, WNetUse::from(n))).collect::<Vec<_>>())
            }),
            "signal" => de::<(u32, bool)>(a).and_then(|(pid, hard)| {
                let who = self.system_person(reg, who)?;
                let res = h.signal(pid, hard);
                (self.audit)("host.signal", &format!("{who} {} process {pid} via the UI program: {}", if hard { "killed" } else { "asked to stop" }, if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            // F-SDK-1820: the machine's own devices. Reads are for the signed-in person; the keys and sliders of the screen at the machine are for whoever is there (D-DEVICEKEYS-01), every other change is for an administrator and is an audit line by names.
            "backlights" => de::<(iyakki_core_api::LightKind,)>(a).and_then(|(k,)| {
                self.signed_in(who)?;
                ser(&h.backlights(k))
            }),
            "backlight_step" => de::<(iyakki_core_api::LightKind, iyakki_core_api::LightOp)>(a).and_then(|(k, op)| {
                let who = self.key_person(reg, who, "change a backlight", true)?;
                let res = h.backlight_step(k, op);
                (self.audit)("host.backlight", &format!("{who} stepped the {k:?} light {op:?} via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            "backlight_test" => de::<(iyakki_core_api::LightKind,)>(a).and_then(|(k,)| {
                let who = self.admin_person(reg, who, "test a backlight")?;
                let res = h.backlight_test(k);
                (self.audit)("host.backlight", &format!("{who} tested the {k:?} light via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            "backlight_set" => de::<(iyakki_core_api::LightKind, u8)>(a).and_then(|(k, pct)| {
                let who = self.key_person(reg, who, "set a backlight", true)?;
                let res = h.backlight_set(k, pct);
                (self.audit)("host.backlight", &format!("{who} set the {k:?} light via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            "radio_switches" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.radio_switches())
            }
            "radio_toggle" => de::<(iyakki_core_api::RadioKind,)>(a).and_then(|(k,)| {
                let who = self.key_person(reg, who, "switch a radio", false)?;
                let res = h.radio_toggle(k);
                (self.audit)("host.radio", &format!("{who} pressed the {k:?} radio key via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            // the screen saver's dim, off and back: the program of the machine's own screen asks it also at the sign-in screen, so no person is needed; it can set no
            // value of its own choosing (only a percent of what the panel was, or off), the core keeps the old value in its own file and can always put it back, and
            // a change of state (not every heartbeat) is an audit line by names
            "panel_hold" => de::<(iyakki_core_api::PanelOp,)>(a).and_then(|(op,)| {
                let who = self.key_person(reg, who, "dim the screen", true)?;
                let res = h.panel_hold(op);
                if let Ok(s) = &res {
                    if s.acted {
                        (self.audit)("host.panel", &format!("{who} {op:?} via the UI program"));
                    }
                }
                ser(&res)
            }),
            "apple_keyboard" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.apple_keyboard())
            }
            "apple_keyboard_apply" => de::<(String,)>(a).and_then(|(json,)| {
                let who = self.admin_person(reg, who, "change the keyboard driver")?;
                let res = h.apple_keyboard_apply(&json);
                (self.audit)("host.keyboard", &format!("{who} applied the saved keyboard choices to the Apple drivers via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            "touch_screens" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.touch_screens())
            }
            "touch_probe" => de::<(u8,)>(a).and_then(|(level,)| {
                let who = self.admin_person(reg, who, "probe the touch screen")?;
                let res = h.touch_probe(level);
                (self.audit)("host.touch", &format!("{who} probed the touch screen at step {level} via the UI program: {}", if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            "microphones" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.microphones())
            }
            "cameras" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.cameras())
            }
            "t2_microphone" => {
                no_args(&a)?;
                self.signed_in(who)?;
                ser(&h.t2_microphone())
            }
            "set_t2_microphone" => de::<(bool,)>(a).and_then(|(on,)| {
                let who = self.admin_person(reg, who, "switch the built-in microphone")?;
                let res = h.set_t2_microphone(on);
                (self.audit)("host.t2mic", &format!("{who} switched the T2 microphone {} via the UI program: {}", if on { "on" } else { "off" }, if res.is_ok() { "done" } else { "refused" }));
                ser(&res)
            }),
            other => Err(format!("CoreHost has no call {other}")),
        }
    }
}

/// A call that takes nothing: an argument is refused (a program cannot name a folder or a device on the wire).
fn no_args(a: &Value) -> Result<(), String> {
    match a.as_array() {
        Some(v) if v.is_empty() => Ok(()),
        _ => Err(format!("{NOT_SERVED}: this call takes no argument")),
    }
}

/// `HostFacts` over the connection. A core that does not answer says nothing about the machine (the trait's own empty answers).
pub struct RemoteHostFacts(Link);

/// The UI's end of a served `CoreHost`.
pub fn remote_host_facts(rpc: &Rpc, obj: u64) -> Arc<RemoteHostFacts> {
    Arc::new(RemoteHostFacts(Link { rpc: rpc.clone(), obj }))
}

impl RemoteHostFacts {
    fn get<T: serde::de::DeserializeOwned + Default>(&self, m: &str, args: Value) -> T {
        self.0.ask::<T>("CoreHost", m, args).unwrap_or_default()
    }
}

impl HostFacts for RemoteHostFacts {
    fn cmdline(&self) -> String {
        self.get("cmdline", json!([]))
    }
    fn memory(&self) -> Memory {
        self.0.ask::<WMem>("CoreHost", "memory", json!([])).map(Memory::from).unwrap_or_default()
    }
    fn product_name(&self) -> String {
        self.get("product_name", json!([]))
    }
    fn uptime_secs(&self) -> u64 {
        self.get("uptime_secs", json!([]))
    }
    fn self_owner(&self) -> (u32, u32) {
        self.get("self_owner", json!([]))
    }
    fn shared_memory_dir(&self) -> std::path::PathBuf {
        self.0.ask::<std::path::PathBuf>("CoreHost", "shared_memory_dir", json!([])).unwrap_or_else(|_| std::env::temp_dir())
    }
    fn cpu_times(&self, _r: &SysRoots) -> CpuTimes {
        let (busy, total): (u64, u64) = self.get("cpu_times", json!([]));
        CpuTimes { busy, total }
    }
    fn cpu_count(&self, _r: &SysRoots) -> usize {
        self.0.ask::<usize>("CoreHost", "cpu_count", json!([])).unwrap_or(1)
    }
    fn memory_of(&self, _r: &SysRoots) -> Memory {
        self.0.ask::<WMem>("CoreHost", "memory_of", json!([])).map(Memory::from).unwrap_or_default()
    }
    fn load_average(&self, _r: &SysRoots) -> (f32, f32, f32) {
        self.get("load_average", json!([]))
    }
    fn uptime_of(&self, _r: &SysRoots) -> u64 {
        self.get("uptime_of", json!([]))
    }
    fn hottest_temp(&self, _r: &SysRoots) -> Option<f32> {
        self.get("hottest_temp", json!([]))
    }
    fn net_counters(&self, _r: &SysRoots) -> Vec<NetCounters> {
        self.get::<Vec<(String, u64, u64)>>("net_counters", json!([])).into_iter().map(|(iface, rx, tx)| NetCounters { iface, rx, tx }).collect()
    }
    fn disk_counters(&self, _r: &SysRoots) -> Vec<DiskCounters> {
        self.get::<Vec<(String, u64, u64)>>("disk_counters", json!([])).into_iter().map(|(disk, read, written)| DiskCounters { disk, read, written }).collect()
    }
    fn signal(&self, pid: u32, hard: bool) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreHost", "signal", json!([pid, hard]))?
    }
    fn processes(&self, _r: &SysRoots) -> Vec<Proc> {
        self.get::<Vec<WProc>>("processes", json!([])).into_iter().map(Proc::from).collect()
    }
    fn net_use(&self, _r: &SysRoots, pids: &[u32]) -> std::collections::HashMap<u32, NetUse> {
        self.get::<Vec<(u32, WNetUse)>>("net_use", json!([pids])).into_iter().map(|(p, n)| (p, NetUse::from(n))).collect()
    }
    fn release_text(&self) -> String {
        self.get("release_text", json!([]))
    }
    fn av_bridge_map(&self) -> String {
        self.get("av_bridge_map", json!([]))
    }
    fn t2_mic_hidden(&self) -> bool {
        self.get("t2_mic_hidden", json!([]))
    }
    fn camera_firmware_hardware(&self) -> bool {
        self.get("camera_firmware_hardware", json!([]))
    }
    fn firmware_pack_present(&self, pack_id: &str) -> bool {
        self.get("firmware_pack_present", json!([pack_id]))
    }
    fn family_usage(&self, root_pid: u32) -> (u32, u64, u64) {
        self.get("family_usage", json!([root_pid]))
    }
    fn backlights(&self, which: iyakki_core_api::LightKind) -> Vec<iyakki_core_api::LightInfo> {
        self.get("backlights", json!([which]))
    }
    fn backlight_step(&self, which: iyakki_core_api::LightKind, op: iyakki_core_api::LightOp) -> Result<iyakki_core_api::LightChange, String> {
        self.0.ask::<Result<iyakki_core_api::LightChange, String>>("CoreHost", "backlight_step", json!([which, op]))?
    }
    fn backlight_test(&self, which: iyakki_core_api::LightKind) -> Result<String, String> {
        self.0.ask::<Result<String, String>>("CoreHost", "backlight_test", json!([which]))?
    }
    fn backlight_set(&self, which: iyakki_core_api::LightKind, percent: u8) -> Result<iyakki_core_api::LightChange, String> {
        self.0.ask::<Result<iyakki_core_api::LightChange, String>>("CoreHost", "backlight_set", json!([which, percent]))?
    }
    fn radio_switches(&self) -> Vec<iyakki_core_api::RadioSwitch> {
        self.get("radio_switches", json!([]))
    }
    fn radio_toggle(&self, kind: iyakki_core_api::RadioKind) -> Result<String, String> {
        self.0.ask::<Result<String, String>>("CoreHost", "radio_toggle", json!([kind]))?
    }
    fn panel_hold(&self, op: iyakki_core_api::PanelOp) -> Result<iyakki_core_api::PanelState, String> {
        self.0.ask::<Result<iyakki_core_api::PanelState, String>>("CoreHost", "panel_hold", json!([op]))?
    }
    fn apple_keyboard(&self) -> iyakki_core_api::AppleKeyboard {
        self.get("apple_keyboard", json!([]))
    }
    fn apple_keyboard_apply(&self, keyboard_settings_json: &str) -> Result<Vec<String>, String> {
        self.0.ask::<Result<Vec<String>, String>>("CoreHost", "apple_keyboard_apply", json!([keyboard_settings_json]))?
    }
    fn touch_screens(&self) -> Vec<String> {
        self.get("touch_screens", json!([]))
    }
    fn touch_probe(&self, level: u8) -> Result<String, String> {
        self.0.ask::<Result<String, String>>("CoreHost", "touch_probe", json!([level]))?
    }
    fn microphones(&self) -> Vec<iyakki_core_api::MicInfo> {
        self.get("microphones", json!([]))
    }
    fn cameras(&self) -> Vec<iyakki_core_api::CamInfo> {
        self.get("cameras", json!([]))
    }
    fn t2_microphone(&self) -> iyakki_core_api::T2MicState {
        self.get("t2_microphone", json!([]))
    }
    fn set_t2_microphone(&self, on: bool) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreHost", "set_t2_microphone", json!([on]))?
    }
}

// ---------------------------------------------------------------------------------------------------------------- cloud mode

#[derive(Serialize, Deserialize)]
struct WCloud {
    on: bool,
    forced: bool,
    why: String,
    hidden_apps: Vec<String>,
    hidden_settings_pages: Vec<String>,
    hidden_menu_entries: Vec<String>,
    hidden_device_rows: Vec<String>,
    fn_keys_off: bool,
    audio_services: bool,
    camera_watch: bool,
}

/// A name the core's tables use, as the `&'static str` the mode holds: the set is the core's own small fixed tables, kept once per distinct name.
fn interned(s: &str) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(k) = seen.iter().find(|k| **k == s) {
        return k;
    }
    // bounded: the tables hold a few dozen names; a core that sends more is not believed past 512 distinct ones
    if seen.len() >= 512 {
        return "";
    }
    let k: &'static str = Box::leak(s.to_string().into_boxed_str());
    seen.push(k);
    k
}

fn cloud_to_wire(c: &iyakki_cloudmode::CloudMode) -> WCloud {
    WCloud {
        on: c.on,
        forced: c.forced,
        why: c.why.clone(),
        hidden_apps: c.hidden_apps.iter().map(|a| a.id().to_string()).collect(),
        hidden_settings_pages: c.hidden_settings_pages.iter().map(|s| s.to_string()).collect(),
        hidden_menu_entries: c.hidden_menu_entries.iter().map(|s| s.to_string()).collect(),
        hidden_device_rows: c.hidden_device_rows.iter().map(|s| s.to_string()).collect(),
        fn_keys_off: c.fn_keys_off,
        audio_services: c.audio_services,
        camera_watch: c.camera_watch,
    }
}

fn cloud_from_wire(w: WCloud) -> iyakki_cloudmode::CloudMode {
    iyakki_cloudmode::CloudMode {
        on: w.on,
        forced: w.forced,
        why: w.why,
        hidden_apps: w.hidden_apps.iter().filter_map(|a| App::from_id(a)).collect(),
        hidden_settings_pages: w.hidden_settings_pages.iter().map(|s| interned(s)).filter(|s| !s.is_empty()).collect(),
        hidden_menu_entries: w.hidden_menu_entries.iter().map(|s| interned(s)).filter(|s| !s.is_empty()).collect(),
        hidden_device_rows: w.hidden_device_rows.iter().map(|s| interned(s)).filter(|s| !s.is_empty()).collect(),
        fn_keys_off: w.fn_keys_off,
        audio_services: w.audio_services,
        camera_watch: w.camera_watch,
    }
}

/// The core's cloud mode as the object `CoreCloud` (read only: the setting itself is changed on the Settings page through the settings calls).
pub fn serve_core_cloud(core: Arc<dyn Core>) -> Obj {
    Obj::Served(Arc::new(CloudObj { core }))
}

struct CloudObj {
    core: Arc<dyn Core>,
}

impl Served for CloudObj {
    fn iface(&self) -> &'static str {
        "CoreCloud"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        // the mode shapes every screen, the sign-in screen included, so it is answered to a connection nobody has signed in on (it is the
        // machine's own decision, read only, and names no account)
        let _ = reg;
        match method {
            "detect" => ser(&cloud_to_wire(&self.core.cloud().detect())),
            other => Err(format!("CoreCloud has no call {other}")),
        }
    }
}

/// `CloudModes` over the connection. A core that does not answer is a desktop (the trait's own default: everything shown).
pub struct RemoteCloud(Link);

/// The UI's end of a served `CoreCloud`.
pub fn remote_cloud(rpc: &Rpc, obj: u64) -> Arc<RemoteCloud> {
    Arc::new(RemoteCloud(Link { rpc: rpc.clone(), obj }))
}

impl CloudModes for RemoteCloud {
    fn detect(&self) -> iyakki_cloudmode::CloudMode {
        self.0.ask::<WCloud>("CoreCloud", "detect", json!([])).map(cloud_from_wire).unwrap_or_else(|_| iyakki_cloudmode::CloudMode::desktop())
    }
}

// ---------------------------------------------------------------------------------------------------------------- braille

/// The core's braille door as the object `CoreBraille`; opening a display is a line of the audit log with the person.
pub fn serve_core_braille(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(BrailleObj { core, audit }))
}

struct BrailleObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for BrailleObj {
    fn iface(&self) -> &'static str {
        "CoreBraille"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        let who = crate::served_login::bound(reg)?.unwrap_or_default();
        let b = self.core.braille();
        match method {
            "status" => ser(&b.status()),
            "open" => {
                let cells = b.open();
                (self.audit)("braille.open", &format!("{who} via the UI program: {}", if cells.is_some() { "a display opened" } else { "no display" }));
                match cells {
                    Some(c) => ser(&Some(reg.add(Obj::Served(Arc::new(CellsObj(Mutex::new(c))))))),
                    None => ser(&Option::<u64>::None),
                }
            }
            other => Err(format!("CoreBraille has no call {other}")),
        }
    }
}

/// One open display: its object lives while the program holds it (the connection releases it when it ends or the program drops it).
struct CellsObj(Mutex<Box<dyn BrailleCells>>);

fn key_word(k: BrailleKey) -> String {
    match k {
        BrailleKey::PanLeft => "pan_left".into(),
        BrailleKey::PanRight => "pan_right".into(),
        BrailleKey::FocusPrev => "focus_prev".into(),
        BrailleKey::FocusNext => "focus_next".into(),
        BrailleKey::Route(n) => format!("route:{n}"),
    }
}

fn key_of_word(w: &str) -> Option<BrailleKey> {
    Some(match w {
        "pan_left" => BrailleKey::PanLeft,
        "pan_right" => BrailleKey::PanRight,
        "focus_prev" => BrailleKey::FocusPrev,
        "focus_next" => BrailleKey::FocusNext,
        other => BrailleKey::Route(other.strip_prefix("route:")?.parse().ok()?),
    })
}

impl Served for CellsObj {
    fn iface(&self) -> &'static str {
        "CoreBrailleCells"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        crate::served_login::bound(reg)?;
        let mut c = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match method {
            "width" => ser(&c.width()),
            "put" => de::<(String,)>(a).and_then(|(cells,)| ser(&c.put(&cells))),
            "keys" => ser(&c.keys().into_iter().map(key_word).collect::<Vec<_>>()),
            other => Err(format!("CoreBrailleCells has no call {other}")),
        }
    }
}

/// `BrailleLink` over the connection. A core with no braille door has no display.
pub struct RemoteBraille(Link);

/// The UI's end of a served `CoreBraille`.
pub fn remote_braille(rpc: &Rpc, obj: u64) -> Arc<RemoteBraille> {
    Arc::new(RemoteBraille(Link { rpc: rpc.clone(), obj }))
}

struct RemoteCells {
    link: Link,
    width: usize,
}

impl BrailleCells for RemoteCells {
    fn width(&self) -> usize {
        self.width
    }
    fn put(&mut self, cells: &str) -> Result<(), String> {
        self.link.ask::<Result<(), String>>("CoreBrailleCells", "put", json!([cells]))?
    }
    fn keys(&mut self) -> Vec<BrailleKey> {
        self.link.ask::<Vec<String>>("CoreBrailleCells", "keys", json!([])).unwrap_or_default().iter().filter_map(|w| key_of_word(w)).collect()
    }
}

impl BrailleLink for RemoteBraille {
    fn open(&self) -> Option<Box<dyn BrailleCells>> {
        let obj = self.0.ask::<Option<u64>>("CoreBraille", "open", json!([])).ok()??;
        let link = Link { rpc: self.0.rpc.clone(), obj };
        let width = link.ask::<usize>("CoreBrailleCells", "width", json!([])).ok()?;
        Some(Box::new(RemoteCells { link, width }))
    }
    fn status(&self) -> String {
        self.0.ask::<String>("CoreBraille", "status", json!([])).unwrap_or_else(|e| format!("The core did not answer about a braille display: {e}"))
    }
}
