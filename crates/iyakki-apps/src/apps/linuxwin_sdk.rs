//! LINUX WINDOW on the UI SDK, the shell's side: the app's `LinuxWinPort` over the real sandbox rig (`linuxwin_port.rs`), the person's policy, the install
//! job and the audit line, for the person the tile was opened by. The app is the crate `iyakki-app-linuxwin`; the tile that carries it is
//! `sdk_apps::LinuxWinSdkTile` (the person's choice, like CALENDAR and RADIO). The old screen (`linuxwin.rs` over `iyakki-tile-linuxwin`) stays until the
//! two are the same (docs/development/SDK-MIGRATION-LINUXWIN-NOTES.md). Every call is the old adapter's own (`CxPort`, `ShellRig`, `Bridge`), so the two
//! screens start, install, resize and stop the same way; what this file adds is the threads: a start and an install are *begun* with one call and
//! *asked for* with another, in place of the old tile's channels.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use iyakki_tile_api::linuxwin::{self as t, Live, Screen, Window, WinRig};
use iyakki_ui_sdk::linuxwin::{LinuxWinPort as SdkPort, Program, SandboxInfo, ScreenUpdate, Usage};

use super::linuxwin_port::{CxPort, LinuxWinPort as OldPort, ShellRig};
use super::AppCx;

/// A started window: its process and its screen.
struct Win {
    window: Box<dyn Window>,
    screen: Box<dyn Screen>,
}

/// A start in the background: the answer comes on the channel; setting `cancel` stops the wait.
struct Starting {
    rx: Receiver<Result<Live, String>>,
    cancel: Arc<AtomicBool>,
}

/// The sandbox of the signed-in person. The `AppCx` is a clone of the shell's: the port reads the session's person and policy from it on every call.
pub struct CoreLinuxWinPort {
    cx: AppCx,
    rig: Arc<dyn WinRig>,
    starting: BTreeMap<u32, Starting>,
    windows: BTreeMap<u32, Win>,
    install: Option<Receiver<Result<(), String>>>,
}

impl CoreLinuxWinPort {
    pub fn new(cx: &AppCx) -> CoreLinuxWinPort {
        let rig: Arc<dyn WinRig> = Arc::new(ShellRig(CxPort(cx).rig()));
        CoreLinuxWinPort::with_rig(cx, rig)
    }

    /// The port over a rig of the caller's (tests).
    pub fn with_rig(cx: &AppCx, rig: Arc<dyn WinRig>) -> CoreLinuxWinPort {
        CoreLinuxWinPort { cx: cx.clone(), rig, starting: BTreeMap::new(), windows: BTreeMap::new(), install: None }
    }

    /// How many windows are alive (started and not stopped).
    pub fn alive(&self) -> usize {
        self.windows.len()
    }
}

fn tile_program(p: &Program) -> t::Program {
    p.clone()
}

impl SdkPort for CoreLinuxWinPort {
    fn full_cli(&mut self) -> bool {
        CxPort(&self.cx).full_cli()
    }
    fn can_install(&mut self) -> bool {
        CxPort(&self.cx).can_install()
    }
    fn all_hosts(&mut self) -> bool {
        CxPort(&self.cx).all_hosts()
    }
    fn base_install_running(&mut self) -> bool {
        CxPort(&self.cx).base_install_running()
    }
    fn start_base_install(&mut self) -> Result<(), String> {
        CxPort(&self.cx).start_base_install()
    }
    fn sandbox(&mut self) -> Result<SandboxInfo, String> {
        self.rig.sandbox()
    }
    fn network(&mut self) -> Result<bool, String> {
        self.rig.network()
    }
    fn begin_start(&mut self, program: &Program, w: u32, h: u32, slot: u32) -> Result<(), String> {
        let rig = self.rig.clone();
        let p = tile_program(program);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = channel::<Result<Live, String>>();
        crate::tab::spawn(move || {
            let r = rig.start(&p, w, h, slot, &flag);
            // a receiver that is gone (the app was closed) drops the window here, which stops the sandbox
            let _ = tx.send(r);
        });
        self.starting.insert(slot, Starting { rx, cancel });
        Ok(())
    }
    fn start_answer(&mut self, slot: u32) -> Option<Result<(), String>> {
        let s = self.starting.get(&slot)?;
        let r = match s.rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the start was interrupted".into()),
        };
        self.starting.remove(&slot);
        Some(r.map(|(window, screen)| {
            self.windows.insert(slot, Win { window, screen });
        }))
    }
    fn cancel_start(&mut self, slot: u32) {
        if let Some(s) = self.starting.remove(&slot) {
            s.cancel.store(true, Ordering::SeqCst);
        }
    }
    fn updates(&mut self, slot: u32) -> Vec<ScreenUpdate> {
        self.windows.get(&slot).map(|w| w.screen.take_updates()).unwrap_or_default()
    }
    fn ended(&mut self, slot: u32) -> Option<String> {
        let w = self.windows.get_mut(&slot)?;
        w.screen.ended().or_else(|| (!w.window.alive()).then(|| "the program ended".to_string()))
    }
    fn pointer(&mut self, slot: u32, x: i32, y: i32, buttons: u8) {
        if let Some(w) = self.windows.get(&slot) {
            w.screen.pointer(x, y, buttons);
        }
    }
    fn key(&mut self, slot: u32, down: bool, keysym: u32) {
        if let Some(w) = self.windows.get(&slot) {
            w.screen.key(down, keysym);
        }
    }
    fn cut_text(&mut self, slot: u32, text: &str) {
        if let Some(w) = self.windows.get(&slot) {
            w.screen.cut_text(text);
        }
    }
    fn request_resize(&mut self, slot: u32, w: u32, h: u32) -> bool {
        self.windows.get(&slot).is_some_and(|win| win.screen.request_resize(w, h))
    }
    fn usage(&mut self, slot: u32) -> Usage {
        match self.windows.get(&slot).and_then(|w| w.window.pid()) {
            Some(pid) => self.rig.usage(pid),
            None => Usage::default(),
        }
    }
    fn stop(&mut self, slot: u32) {
        self.cancel_start(slot);
        if let Some(mut w) = self.windows.remove(&slot) {
            w.screen.close();
            w.window.stop();
        }
    }
    fn begin_install(&mut self, package: &str) -> Result<(), String> {
        if !CxPort(&self.cx).can_install() {
            return Err("Only an administrator can install programs for the sandbox.".into());
        }
        let rig = self.rig.clone();
        let pkg = package.to_string();
        let (tx, rx) = channel::<Result<(), String>>();
        crate::tab::spawn(move || {
            let _ = tx.send(rig.install_program(&pkg));
        });
        self.install = Some(rx);
        Ok(())
    }
    fn install_answer(&mut self) -> Option<Result<(), String>> {
        let rx = self.install.as_ref()?;
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the install was interrupted".into()),
        };
        self.install = None;
        Some(r)
    }
    fn last_press_was_command(&mut self) -> bool {
        crate::inputprofile::last_press_was_command()
    }
    fn clipboard_text(&mut self) -> Option<String> {
        crate::ui::clipboard::latest()
    }
    fn set_clipboard(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
}

impl Drop for CoreLinuxWinPort {
    fn drop(&mut self) {
        for (_, s) in std::mem::take(&mut self.starting) {
            s.cancel.store(true, Ordering::SeqCst);
        }
        for (_, mut w) in std::mem::take(&mut self.windows) {
            w.screen.close();
            w.window.stop();
        }
        crate::input::set_alt_passthrough(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Seen {
        pointers: Mutex<Vec<(i32, i32, u8)>>,
        closed: AtomicBool,
        stopped: AtomicBool,
        keys: AtomicU32,
    }

    struct FakeScreen(Arc<Seen>);
    impl Screen for FakeScreen {
        fn ready(&self) -> bool {
            true
        }
        fn ended(&self) -> Option<String> {
            None
        }
        fn take_updates(&self) -> Vec<t::ScreenUpdate> {
            vec![t::ScreenUpdate::Full { w: 2, h: 1, rgba: vec![1, 2, 3, 255, 4, 5, 6, 255] }]
        }
        fn pointer(&self, x: i32, y: i32, buttons: u8) {
            self.0.pointers.lock().unwrap().push((x, y, buttons));
        }
        fn key(&self, _down: bool, _keysym: u32) {
            self.0.keys.fetch_add(1, Ordering::SeqCst);
        }
        fn cut_text(&self, _text: &str) {}
        fn request_resize(&self, _w: u32, _h: u32) -> bool {
            true
        }
        fn close(&mut self) {
            self.0.closed.store(true, Ordering::SeqCst);
        }
    }

    struct FakeWindow(Arc<Seen>);
    impl Window for FakeWindow {
        fn alive(&mut self) -> bool {
            true
        }
        fn pid(&self) -> Option<u32> {
            Some(7)
        }
        fn stop(&mut self) {
            self.0.stopped.store(true, Ordering::SeqCst);
        }
    }

    struct FakeRig(Arc<Seen>);
    impl WinRig for FakeRig {
        fn sandbox(&self) -> Result<SandboxInfo, String> {
            Ok(SandboxInfo { ready: true, programs: vec![t::Program { id: "xterm".into(), name: "XTerm".into(), exec: vec!["xterm".into()] }], network: false })
        }
        fn network(&self) -> Result<bool, String> {
            Ok(false)
        }
        fn start(&self, _p: &t::Program, _w: u32, _h: u32, _slot: u32, _cancel: &AtomicBool) -> Result<Live, String> {
            Ok((Box::new(FakeWindow(self.0.clone())), Box::new(FakeScreen(self.0.clone()))))
        }
        fn usage(&self, pid: u32) -> Usage {
            Usage { procs: pid, rss_kb: 2048, ticks: 5 }
        }
        fn install_program(&self, _package: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "the background work did not answer".to_string()))
    }

    #[test]
    fn the_port_starts_a_window_on_a_thread_passes_the_input_and_stops_the_sandbox() {
        let cx = crate::apps::tests::cx_with_admin_store("lwsdk-port");
        let seen = Arc::new(Seen::default());
        let mut p = CoreLinuxWinPort::with_rig(&cx, Arc::new(FakeRig(seen.clone())));
        assert!(p.full_cli() && p.can_install() && p.sandbox().unwrap().ready);
        let prog = p.sandbox().unwrap().programs[0].clone();
        p.begin_start(&prog, 640, 400, 0).unwrap();
        assert_eq!(wait(|| p.start_answer(0)), Ok(()));
        assert_eq!(p.alive(), 1);
        assert!(matches!(p.updates(0).as_slice(), [ScreenUpdate::Full { w: 2, h: 1, .. }]));
        p.pointer(0, 3, 4, 1);
        p.key(0, true, 97);
        assert_eq!((seen.pointers.lock().unwrap().clone(), seen.keys.load(Ordering::SeqCst)), (vec![(3, 4, 1)], 1));
        assert_eq!(p.usage(0).procs, 7, "the process table is asked for the window's pid");
        assert!(p.request_resize(0, 800, 600));
        assert_eq!(p.ended(0), None);
        p.stop(0);
        assert!(seen.closed.load(Ordering::SeqCst) && seen.stopped.load(Ordering::SeqCst), "the screen is closed and the sandbox stopped");
        assert_eq!(p.alive(), 0);
        // an install runs on a thread and answers once
        p.begin_install("xterm").unwrap();
        assert_eq!(wait(|| p.install_answer()), Ok(()));
        assert_eq!(p.install_answer(), None);
    }

    #[test]
    fn dropping_the_port_stops_every_window_and_the_tile_is_the_old_tiles_name_and_colour() {
        let cx = crate::apps::tests::cx_with_admin_store("lwsdk-drop");
        let seen = Arc::new(Seen::default());
        {
            let mut p = CoreLinuxWinPort::with_rig(&cx, Arc::new(FakeRig(seen.clone())));
            let prog = p.sandbox().unwrap().programs[0].clone();
            p.begin_start(&prog, 640, 400, 2).unwrap();
            assert_eq!(wait(|| p.start_answer(2)), Ok(()));
        }
        assert!(seen.stopped.load(Ordering::SeqCst));
        use crate::apps::App;
        let tile = super::super::sdk_apps::LinuxWinSdkTile::new();
        let old = crate::apps::linuxwin::LinuxWinApp::new(&cx);
        assert_eq!((tile.title(), tile.accent()), (old.title(), old.accent()));
        assert!(!tile.wants_alt(), "the list asks for nothing");
    }
}
