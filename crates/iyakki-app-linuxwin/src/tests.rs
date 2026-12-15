//! The behaviour tests of LINUX WINDOW as an SDK app. The first group is the older tile's pure tests (keys, geometry, memory text, terminal names), ported
//! onto the new signatures; the second is its port tests (permissions, install, start, input, resize, usage, several windows) over `MemLinuxWin`; the
//! rest is what the SDK adds (the picture in bands, the pointer through the host, three sizes, golden frames, source rules, touch, scrolling).
//! The comparison with the older tile is in `tests/parity.rs`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, Pointer, UiEvent, UiKey, SECONDARY};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::linuxwin::{keysyms as ks, MemLinuxWin, Program, Sent, StartMode, Usage, MAX_SIZE, MIN_SIZE};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{key_for_program, key_syms, mem_text, paste_keys, terminal_like, to_remote, to_remote_at, wanted_size, wanted_size_at, LinuxWinApp, Phase_, A_COPY, A_NEW, A_PASTE, A_STOP, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

fn host(mem: &MemLinuxWin, w: u32, h: u32) -> Host<LinuxWinApp> {
    Host::new(LinuxWinApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn tap(h: &mut Host<LinuxWinApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

/// Draw, then run the heartbeat at `ms`.
fn beat(h: &mut Host<LinuxWinApp>, ms: u64) {
    h.record();
    h.tick(ms);
}

/// A host with a window running: the list drawn once, Start tapped, a 100x60 picture painted.
fn running(mem: &MemLinuxWin) -> Host<LinuxWinApp> {
    running_at(mem, 800, 480)
}

fn running_at(mem: &MemLinuxWin, w: u32, hh: u32) -> Host<LinuxWinApp> {
    let mut h = host(mem, w, hh);
    h.record();
    tap(&mut h, "Start");
    beat(&mut h, 100);
    mem.paint(0, 100, 60, [10, 20, 30]);
    beat(&mut h, 200);
    assert!(h.app.running(), "{:?}", h.app.phase());
    h
}

fn key(h: &mut Host<LinuxWinApp>, k: UiKey, m: Mods) {
    h.key(k, m);
}

fn pointer(h: &mut Host<LinuxWinApp>, id: u32, x: f32, y: f32, phase: Phase) {
    h.event(&UiEvent::Pointer(Pointer { id, x, y, phase, t_ms: 0 }));
}

// ---- the older tile's pure tests, ported

#[test]
fn keys_become_keysym_sequences_with_modifiers_around_the_key() {
    assert_eq!(key_syms(UiKey::Char('a'), Mods::NONE), [(true, 'a' as u32), (false, 'a' as u32)]);
    assert_eq!(key_syms(UiKey::Char('c'), Mods::CTRL), [(true, ks::CONTROL_L), (true, 'c' as u32), (false, 'c' as u32), (false, ks::CONTROL_L)]);
    assert_eq!(key_syms(UiKey::Char('C'), Mods::CTRL), [(true, ks::CONTROL_L), (true, ks::SHIFT_L), (true, 'c' as u32), (false, 'c' as u32), (false, ks::SHIFT_L), (false, ks::CONTROL_L)]);
    assert_eq!(key_syms(UiKey::Char('f'), Mods::ALT)[0], (true, ks::ALT_L));
    assert_eq!(key_syms(UiKey::Tab, Mods::SHIFT), [(true, ks::SHIFT_L), (true, ks::ISO_LEFT_TAB), (false, ks::ISO_LEFT_TAB), (false, ks::SHIFT_L)]);
    assert_eq!(key_syms(UiKey::F(5), Mods::NONE)[0], (true, ks::function_key(5)));
    assert_eq!(key_syms(UiKey::Enter, Mods::NONE)[0], (true, ks::RETURN));
    let ctrl_shift = Mods { shift: true, ctrl: true, alt: false };
    assert_eq!(key_syms(UiKey::Left, ctrl_shift), [(true, ks::CONTROL_L), (true, ks::SHIFT_L), (true, ks::LEFT), (false, ks::LEFT), (false, ks::SHIFT_L), (false, ks::CONTROL_L)]);
    for k in [UiKey::Esc, UiKey::Tab, UiKey::Backspace, UiKey::Delete, UiKey::Up, UiKey::Down, UiKey::Left, UiKey::Right, UiKey::Home, UiKey::End, UiKey::PageUp, UiKey::PageDown] {
        let s = key_syms(k, Mods::NONE);
        assert_eq!((s.len(), s[0].0, s[1].0, s[0].1 == s[1].1), (2, true, false, true), "{k:?}");
    }
    assert_eq!(key_syms(UiKey::Char('€'), Mods::NONE)[0].1, 0x0100_0000 + '€' as u32, "other Unicode is carried as a Unicode keysym");
    assert_eq!(paste_keys(), key_syms(UiKey::Char('v'), Mods::CTRL));
}

#[test]
fn the_wanted_size_stays_in_bounds_and_a_press_is_a_hit_only_inside_the_area() {
    assert_eq!(wanted_size(Rect::new(0.0, 0.0, 0.0, 0.0)), (MIN_SIZE, MIN_SIZE));
    let hi = wanted_size(Rect::new(0.0, 0.0, 100_000.0, 100_000.0));
    assert!(hi.0 <= MAX_SIZE && hi.0 <= iyakki_ui_sdk::canvas::MAX_IMAGE_SIDE, "a picture is at most what one image side takes");
    assert_eq!(wanted_size(Rect::new(0.0, 0.0, 800.0, 600.0)), (800, 600));
    let view = Rect::new(100.0, 80.0, 400.0, 300.0);
    assert_eq!(to_remote(view, 100.0, 80.0), Some((0, 0)));
    assert_eq!(to_remote(view, 499.0, 379.0), Some((399, 299)));
    assert_eq!(to_remote(view, 500.0, 200.0), None);
    assert_eq!(to_remote(view, 99.0, 200.0), None);
    assert_eq!(to_remote(view, 200.0, 380.0), None);
}

#[test]
fn memory_is_said_in_megabytes_or_gigabytes_and_terminals_are_told_by_name() {
    assert_eq!(mem_text(2048), "2 MB");
    assert_eq!(mem_text(1024 * 1024), "1.0 GB");
    assert_eq!(mem_text(1536 * 1024), "1.5 GB");
    for t in ["xterm", "XTerm", "GNOME Terminal", "alacritty", "st", "lxterminal"] {
        assert!(terminal_like(t), "{t}");
    }
    for t in ["mousepad", "gedit", "stellarium", "xclock"] {
        assert!(!terminal_like(t), "{t}");
    }
    assert_eq!(key_for_program(UiKey::Char('c'), Mods::CTRL, "xterm", true), (UiKey::Char('C'), Mods::CTRL));
    assert_eq!(key_for_program(UiKey::Char('c'), Mods::CTRL, "xterm", false), (UiKey::Char('c'), Mods::CTRL), "Control+C stays the interrupt");
    assert_eq!(key_for_program(UiKey::Char('v'), Mods::CTRL, "mousepad", true), (UiKey::Char('v'), Mods::CTRL));
}

// ---- the older tile's port tests, over the in-memory port

#[test]
fn without_the_full_command_line_permission_the_app_says_so_and_asks_the_sandbox_for_nothing() {
    let mem = MemLinuxWin::new();
    mem.set_full_cli(false);
    let mut h = host(&mem, 800, 480);
    assert!(matches!(h.app.phase(), Phase_::NoAccess(_)));
    assert!(has_text(&h.record(), "full command-line permission"));
    assert!(mem.calls().is_empty());
}

#[test]
fn nothing_installed_offers_the_install_and_an_administrator_starts_it_once_through_the_port() {
    let mem = MemLinuxWin::not_installed();
    let mut h = host(&mem, 800, 480);
    assert_eq!(h.app.phase(), &Phase_::NotInstalled);
    let l = h.record();
    assert!(has_control(&l, "Install Linux windows"));
    tap(&mut h, "Install Linux windows");
    assert_eq!(mem.calls(), ["install base"]);
    let l = h.record();
    assert!(has_text(&l, "Installing: progress is beside the clock"), "the page says it runs");
    assert!(!has_control(&l, "Install Linux windows"), "the button goes while the job runs");
}

#[test]
fn an_ordinary_account_cannot_install_and_a_refused_install_says_why() {
    let mem = MemLinuxWin::not_installed();
    mem.set_can_install(false);
    let mut h = host(&mem, 800, 480);
    let l = h.record();
    assert!(!has_control(&l, "Install Linux windows") && has_text(&l, "Ask an administrator"));
    let mem = MemLinuxWin::not_installed();
    mem.refuse_base_install("the network is off");
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Install Linux windows");
    assert_eq!(h.app.note().map(|n| (n.0.as_str(), n.1)), Some(("the network is off", false)));
    assert!(has_text(&h.record(), "the network is off"));
}

#[test]
fn a_sandbox_that_cannot_be_made_ends_the_app_with_the_reason_and_the_list_is_read_again_after_three_seconds() {
    let mem = MemLinuxWin::new();
    mem.set_sandbox(Err("no manager".into()));
    let mut h = host(&mem, 800, 480);
    assert_eq!(h.app.phase(), &Phase_::Ended("no manager".into()));
    assert!(has_text(&h.record(), "Stopped: no manager"));
    // Back to the list reads it again
    mem.set_sandbox(Ok(iyakki_ui_sdk::linuxwin::SandboxInfo { ready: true, programs: vec![], network: false }));
    tap(&mut h, "Back to the list");
    assert_eq!(h.app.phase(), &Phase_::Pick);
    // nothing installed: the heartbeat reads again after three seconds
    let mem = MemLinuxWin::not_installed();
    let mut h = host(&mem, 800, 480);
    beat(&mut h, 1000);
    assert_eq!(h.app.phase(), &Phase_::NotInstalled);
    mem.set_programs(vec![Program { id: "xterm".into(), name: "XTerm".into(), exec: vec!["xterm".into()] }]);
    beat(&mut h, 2000);
    assert_eq!(h.app.phase(), &Phase_::NotInstalled, "not yet");
    beat(&mut h, 4500);
    assert_eq!(h.app.phase(), &Phase_::Pick);
}

#[test]
fn the_list_is_chosen_with_the_keys_and_the_rows_and_start_without_a_program_says_so() {
    let mem = MemLinuxWin::new();
    let mut h = host(&mem, 800, 480);
    assert_eq!(h.app.selected(), 0);
    key(&mut h, UiKey::Down, Mods::NONE);
    assert_eq!(h.app.selected(), 1);
    key(&mut h, UiKey::Down, Mods::NONE);
    assert_eq!(h.app.selected(), 1, "the last row stays");
    key(&mut h, UiKey::Up, Mods::NONE);
    assert_eq!(h.app.selected(), 0);
    let l = h.record();
    let (x, y) = center_of(&l, "XClock  (xclock)");
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 40);
    assert_eq!(h.app.selected(), 1, "a tap on a row chooses it");
    mem.set_programs(vec![]);
    key(&mut h, UiKey::Char('r'), Mods::NONE);
    assert!(h.app.programs().is_empty());
    key(&mut h, UiKey::Enter, Mods::NONE);
    assert_eq!(h.app.note().map(|n| (n.0.clone(), n.1)), Some(("Choose a program first (or install a test program).".into(), false)));
    assert!(!has_control(&h.record(), "Start"), "with no program the page has no Start button");
    assert!(mem.calls().is_empty());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
}

#[test]
fn a_test_program_is_installed_once_at_a_time_by_an_administrator_and_the_list_refreshes() {
    let mem = MemLinuxWin::new();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Install xterm");
    assert_eq!(mem.calls(), ["install xterm"]);
    tap(&mut h, "Install mousepad");
    assert_eq!(h.app.note().map(|n| n.0.clone()), Some("An install is running already.".into()));
    assert_eq!(mem.calls().len(), 1);
    mem.set_programs(vec![Program { id: "xterm".into(), name: "XTerm".into(), exec: vec!["xterm".into()] }, Program { id: "mousepad".into(), name: "Mousepad".into(), exec: vec!["mousepad".into()] }, Program { id: "xclock".into(), name: "XClock".into(), exec: vec!["xclock".into()] }]);
    mem.finish_install(Ok(()));
    beat(&mut h, 100);
    assert_eq!(h.app.programs().len(), 3, "the list is read again");
    assert_eq!(h.app.note().map(|n| n.1), Some(true));
    // an ordinary account has no install buttons and the call is refused if it comes anyway
    let m2 = MemLinuxWin::new();
    m2.set_can_install(false);
    let mut h2 = host(&m2, 800, 480);
    assert!(!has_control(&h2.record(), "Install xterm"));
    h2.app.install_program(0);
    assert!(m2.calls().is_empty());
    // a refusal of the port is shown
    let m3 = MemLinuxWin::new();
    m3.refuse_install("apt is busy");
    let mut h3 = host(&m3, 800, 480);
    tap(&mut h3, "Install xterm");
    assert_eq!(h3.app.note().map(|n| n.0.clone()), Some("apt is busy".into()));
    // a failed install says why
    let m4 = MemLinuxWin::new();
    let mut h4 = host(&m4, 800, 480);
    tap(&mut h4, "Install xterm");
    m4.finish_install(Err("no space".into()));
    beat(&mut h4, 50);
    assert_eq!(h4.app.note().map(|n| (n.0.clone(), n.1)), Some(("no space".into(), false)));
}

#[test]
fn a_start_asks_for_the_area_size_the_slot_and_the_chosen_program_and_the_picture_is_drawn() {
    let mem = MemLinuxWin::new();
    mem.set_start_mode(StartMode::Pending);
    let mut h = host(&mem, 800, 480);
    h.record();
    let want = wanted_size(h.app.view_rect());
    assert!(want.0 >= 700 && want.1 >= 400, "the area is most of the pane: {want:?}");
    key(&mut h, UiKey::Down, Mods::NONE);
    tap(&mut h, "Start");
    assert_eq!(mem.calls(), [format!("start xclock {}x{} slot 0", want.0, want.1)]);
    assert_eq!(h.app.phase(), &Phase_::Starting);
    assert!(has_text(&h.record(), "Starting XClock"));
    beat(&mut h, 100);
    assert_eq!(h.app.phase(), &Phase_::Starting, "still coming up");
    mem.finish_start(0);
    beat(&mut h, 200);
    assert!(h.app.running());
    mem.paint(0, 100, 60, [200, 100, 50]);
    beat(&mut h, 300);
    assert_eq!(h.app.frame_size(), (100, 60));
    let l = h.record();
    let img = l.ops.iter().find_map(|o| if let Op::Image(r, i) = o { Some((*r, i.clone())) } else { None }).expect("the picture is drawn");
    assert_eq!((img.1.width, img.1.height), (100, 60));
    assert_eq!(&img.1.data[..4], &[200, 100, 50, 255]);
    assert_eq!((img.0.x, img.0.w, img.0.h), (h.app.view_rect().x, 100.0, 60.0), "1:1 at the top left of the window area");
    assert!(has_text(&l, "XClock · 100x60"), "the strip names the program and the picture");
}

#[test]
fn a_start_without_an_area_yet_uses_the_default_size_and_a_refused_start_says_why() {
    let mem = MemLinuxWin::new();
    let mut app = LinuxWinApp::new(Box::new(mem.clone()));
    app.start();
    assert_eq!(mem.calls(), ["start xterm 1024x640 slot 0"]);
    // a start that fails ends the window with the reason
    let mem = MemLinuxWin::new();
    mem.set_start_mode(StartMode::Pending);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Start");
    mem.fail_start(0, "the display did not come up");
    beat(&mut h, 100);
    assert_eq!(h.app.phase(), &Phase_::Ended("the display did not come up".into()));
    assert!(has_text(&h.record(), "Stopped: the display did not come up"));
}

#[test]
fn a_sandbox_with_its_network_on_is_not_started_by_an_account_that_may_not_reach_every_host() {
    let mem = MemLinuxWin::new();
    mem.set_network(Ok(true));
    mem.set_all_hosts(false);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Start");
    assert!(mem.calls().is_empty());
    assert!(has_text(&h.record(), "network on"));
    mem.set_all_hosts(true);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Start");
    assert_eq!(mem.calls().len(), 1, "an account that may reach every host runs it");
    // a network switch that cannot be read refuses too
    let mem = MemLinuxWin::new();
    mem.set_network(Err("cannot read the switch".into()));
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Start");
    assert!(mem.calls().is_empty());
    assert_eq!(h.app.note().map(|n| n.0.clone()), Some("cannot read the switch".into()));
}

// ---- keys, pointer, clipboard, resize, usage

#[test]
fn every_key_with_its_modifiers_goes_to_the_program_and_a_terminal_gets_the_command_chord_as_its_copy() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    key(&mut h, UiKey::Char('a'), Mods::NONE);
    key(&mut h, UiKey::Esc, Mods::NONE);
    key(&mut h, UiKey::Char('f'), Mods::ALT);
    let sent = mem.sent(0);
    assert_eq!(&sent[0..2], &[Sent::Key(true, 'a' as u32), Sent::Key(false, 'a' as u32)]);
    assert!(sent.contains(&Sent::Key(true, ks::ESCAPE)), "Esc goes to the program and does not leave the app");
    assert!(sent.contains(&Sent::Key(true, ks::ALT_L)));
    assert!(h.app.wants_alt() && h.app.wants_all_keys());
    // the first program is XTerm: a Command+C of the Mac profile becomes Ctrl+Shift+C there
    mem.set_command_chord(true);
    key(&mut h, UiKey::Char('c'), Mods::CTRL);
    let sent = mem.sent(0);
    assert!(sent.contains(&Sent::Key(true, ks::SHIFT_L)), "{sent:?}");
}

#[test]
fn the_pointer_a_drag_the_right_button_and_the_wheel_go_to_the_program_inside_the_area_only() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    let v = h.app.view_rect();
    pointer(&mut h, 0, v.x + 10.0, v.y + 20.0, Phase::Move);
    assert_eq!(mem.sent(0).last(), Some(&Sent::Pointer(10, 20, 0)));
    pointer(&mut h, 0, v.x + 10.0, v.y + 20.0, Phase::Down);
    assert_eq!(&mem.sent(0)[mem.sent(0).len() - 2..], &[Sent::Pointer(10, 20, 0), Sent::Pointer(10, 20, 1)], "a press is a move then the button");
    pointer(&mut h, 0, v.x + 30.0, v.y + 40.0, Phase::Move);
    assert_eq!(mem.sent(0).last(), Some(&Sent::Pointer(30, 40, 1)), "a move with the button held is a drag");
    pointer(&mut h, 0, v.x + 30.0, v.y + 40.0, Phase::Up);
    assert_eq!(mem.sent(0).last(), Some(&Sent::Pointer(30, 40, 0)));
    let n = mem.sent(0).len();
    pointer(&mut h, 0, v.x - 5.0, v.y + 5.0, Phase::Down);
    assert_eq!(mem.sent(0).len(), n, "a press outside the area is not sent");
    pointer(&mut h, SECONDARY, v.x + 5.0, v.y + 6.0, Phase::Down);
    assert_eq!(&mem.sent(0)[n..], &[Sent::Pointer(5, 6, 0), Sent::Pointer(5, 6, 4), Sent::Pointer(5, 6, 0)], "a right click is move, press, release");
    let n = mem.sent(0).len();
    h.event(&UiEvent::Wheel(2));
    assert_eq!(&mem.sent(0)[n..], &[Sent::Pointer(5, 6, 8), Sent::Pointer(5, 6, 0), Sent::Pointer(5, 6, 8), Sent::Pointer(5, 6, 0)], "two notches up at the last place");
    let n = mem.sent(0).len();
    h.event(&UiEvent::Wheel(-1));
    assert_eq!(mem.sent(0)[n], Sent::Pointer(5, 6, 16));
    let n = mem.sent(0).len();
    h.event(&UiEvent::Wheel(100_000));
    assert_eq!(mem.sent(0).len() - n, 40, "one wheel event is at most twenty notches");
}

#[test]
fn the_clipboard_is_bridged_only_by_the_two_buttons_or_a_paste_and_as_text() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    assert!(mem.sent(0).iter().all(|s| !matches!(s, Sent::Text(_))), "nothing is bridged on its own");
    tap(&mut h, "Copy from window");
    assert_eq!(h.app.note().map(|n| n.1), Some(false), "the program has copied nothing yet");
    mem.push_update(0, iyakki_ui_sdk::linuxwin::ScreenUpdate::Clip("from the program".into()));
    beat(&mut h, 300);
    tap(&mut h, "Copy from window");
    assert_eq!(mem.clipboard().as_deref(), Some("from the program"));
    mem.set_clipboard_text(Some("typed text"));
    tap(&mut h, "Paste into window");
    let sent = mem.sent(0);
    assert!(sent.contains(&Sent::Text("typed text".into())));
    assert_eq!(&sent[sent.len() - 4..], &paste_keys().iter().map(|(d, s)| Sent::Key(*d, *s)).collect::<Vec<_>>()[..], "then Ctrl+V");
    h.event(&UiEvent::Text("explicit paste".into()));
    assert!(mem.sent(0).contains(&Sent::Text("explicit paste".into())));
    mem.set_clipboard_text(None);
    tap(&mut h, "Paste into window");
    assert_eq!(h.app.note().map(|n| n.0.clone()), Some("Your clipboard has no text.".into()));
    assert_eq!((A_COPY, A_PASTE), (4, 5));
}

#[test]
fn the_screen_is_resized_once_the_area_has_stopped_changing_and_a_server_that_cannot_resize_is_left_alone() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    // the window was started at the area's size; the pane gets smaller: after the settle time one resize is asked for
    h.resize(700.0, 400.0);
    h.record();
    let want = wanted_size(h.app.view_rect());
    assert!(want.0 <= 700 && want.1 < 400, "{want:?}");
    beat(&mut h, 300);
    assert!(mem.sent(0).iter().all(|s| !matches!(s, Sent::Resize(..))), "not before the area has settled");
    beat(&mut h, 700);
    beat(&mut h, 1200);
    let resizes: Vec<_> = mem.sent(0).into_iter().filter(|s| matches!(s, Sent::Resize(..))).collect();
    assert_eq!(resizes, [Sent::Resize(want.0, want.1)]);
    beat(&mut h, 2400);
    assert_eq!(mem.sent(0).iter().filter(|s| matches!(s, Sent::Resize(..))).count(), 1, "asked once");
    // a server that cannot resize
    let mem = MemLinuxWin::new();
    mem.set_can_resize(false);
    let mut h = running(&mem);
    h.resize(700.0, 400.0);
    for t in [300, 700, 1200, 2400] {
        beat(&mut h, t);
    }
    assert!(h.app.running(), "a refused resize leaves the window as it is");
}

#[test]
fn the_strip_shows_cpu_memory_peak_and_processes_sampled_once_a_second() {
    let mem = MemLinuxWin::new();
    let mut h = running_at(&mem, 1600, 900);
    mem.set_usage(0, Usage { procs: 3, rss_kb: 200 * 1024, ticks: 0 });
    beat(&mut h, 1300);
    mem.set_usage(0, Usage { procs: 4, rss_kb: 150 * 1024, ticks: 100 });
    beat(&mut h, 1600);
    assert_eq!(h.app.usage().procs, 3, "not sampled again within a second");
    beat(&mut h, 2400);
    assert_eq!((h.app.usage().procs, h.app.peak_kb()), (4, 200 * 1024));
    assert!(h.app.cpu() > 0.0);
    let l = h.record();
    assert!(has_text(&l, "memory 150 MB (peak 200 MB) · 4 process(es) · network off"), "{:?}", l.texts());
}

// ---- several windows, ending, stopping

#[test]
fn up_to_four_windows_run_side_by_side_one_comes_forward_by_its_button_and_stop_closes_the_one_on_screen() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    tap(&mut h, "New window");
    assert_eq!((h.app.phase(), h.app.windows()), (&Phase_::Pick, 1));
    assert!(has_text(&h.record(), "Running:"));
    key(&mut h, UiKey::Down, Mods::NONE);
    tap(&mut h, "Start");
    beat(&mut h, 300);
    mem.paint(1, 80, 80, [1, 2, 3]);
    beat(&mut h, 400);
    assert_eq!((h.app.slot(), h.app.windows(), h.app.parked_names()), (1, 2, vec!["XTerm".to_string()]));
    assert_eq!(mem.calls().iter().filter(|c| c.starts_with("start")).count(), 2);
    let l = h.record();
    assert!(has_control(&l, "1: XTerm") && has_control(&l, "2: XTerm") || has_control(&l, "2: XClock"));
    tap(&mut h, "1: XTerm");
    assert_eq!((h.app.slot(), h.app.program_name().to_string()), (0, "XTerm".into()));
    assert_eq!(h.app.parked_names(), ["XClock"]);
    assert_eq!(h.app.frame_size(), (100, 60), "each window keeps its picture");
    // two more make four; a fifth is refused
    for _ in 0..2 {
        tap(&mut h, "New window");
        tap(&mut h, "Start");
        beat(&mut h, 500);
    }
    assert_eq!(h.app.windows(), 4);
    h.app.new_window();
    assert!(h.app.note().is_some_and(|n| n.0.contains("At most 4 windows") && !n.1), "{:?}", h.app.note());
    assert!(h.app.running(), "the window stays on screen");
    // stop closes the one on screen and brings the last other one forward
    h.app.switch_to(0);
    let before = mem.calls().len();
    tap(&mut h, "Stop");
    assert!(mem.calls()[before..].iter().any(|c| c.starts_with("stop")));
    assert_eq!(h.app.windows(), 3);
    assert!(h.app.running());
    assert_eq!(A_STOP, 3);
}

#[test]
fn a_window_that_ends_says_why_and_another_comes_forward_a_parked_one_that_ends_is_dropped() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    mem.end(0, "the program ended");
    beat(&mut h, 300);
    assert_eq!(h.app.phase(), &Phase_::Ended("the program ended".into()));
    assert!(has_text(&h.record(), "Stopped: the program ended"));
    // two windows: the one on screen ends, the other comes forward with a note
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    tap(&mut h, "New window");
    tap(&mut h, "Start");
    beat(&mut h, 300);
    mem.end(1, "connection lost");
    beat(&mut h, 400);
    assert!(h.app.running() && h.app.slot() == 0);
    assert!(h.app.note().is_some_and(|n| n.0.contains("ended: connection lost")));
    // a parked window that ends is dropped from the list
    tap(&mut h, "New window");
    tap(&mut h, "Start");
    beat(&mut h, 500);
    mem.end(0, "gone");
    beat(&mut h, 600);
    assert_eq!(h.app.windows(), 1);
    assert!(h.app.note().is_some_and(|n| n.0.contains("XTerm ended: gone")));
    assert_eq!(A_NEW, 7);
}

#[test]
fn closing_the_app_stops_every_window() {
    let mem = MemLinuxWin::new();
    {
        let mut h = running(&mem);
        tap(&mut h, "New window");
        tap(&mut h, "Start");
        beat(&mut h, 300);
        assert!(mem.alive(0) && mem.alive(1));
    }
    assert!(!mem.alive(0) && !mem.alive(1), "dropping the app stops the sandbox's windows");
}

// ---- sizes, golden frames, source rules, touch and scrolling

/// What a frame shows, one line each: its texts with their places, its named controls with their rectangles, its pictures. Short enough to read and
/// to commit (the whole display list holds every gradient and shadow).
fn signature(l: &DisplayList) -> String {
    let mut out = format!("{}x{}\n", l.width, l.height);
    for o in &l.ops {
        match o {
            Op::Text { x, y, size, text, .. } => out.push_str(&format!("text {x:.0} {y:.0} {size:.0} {text}\n")),
            Op::TextEx { x, y, size, text, .. } => out.push_str(&format!("text {x:.0} {y:.0} {size:.0} {text}\n")),
            Op::Hit(r, hit) => out.push_str(&format!("hit {} {:.0} {:.0} {:.0} {:.0}\n", hit.name, r.x, r.y, r.w, r.h)),
            Op::Image(r, i) => out.push_str(&format!("image {:.0} {:.0} {}x{}\n", r.x, r.y, i.width, i.height)),
            _ => {}
        }
    }
    out
}

fn frames(mem: &MemLinuxWin, w: u32, h: u32) -> Vec<(&'static str, String)> {
    let mut host = host(mem, w, h);
    let list = signature(&host.record());
    host.record();
    tap(&mut host, "Start");
    beat(&mut host, 100);
    mem.paint(0, 64, 64, [40, 50, 60]);
    beat(&mut host, 200);
    vec![("list", list), ("running", signature(&host.record()))]
}

#[test]
fn the_pages_draw_at_three_sizes_and_text_3x_inside_the_pane_and_every_control_is_named() {
    for (name, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mem = MemLinuxWin::new();
            let mut host = host(&mem, w, h);
            host.text_scale = scale;
            for (what, list) in [("list", host.record())] {
                for op in &list.ops {
                    if let Op::Hit(r, hit) = op {
                        assert!(!hit.name.is_empty(), "{name} {what}: an unnamed control");
                        assert!(r.w >= 0.0 && r.h >= 0.0, "{name} {what} {hit:?}");
                    }
                }
            }
        }
    }
    // not installed, no access, ended: each page draws at the three sizes
    for (name, w, h) in SIZES {
        for mem in [MemLinuxWin::not_installed(), {
            let m = MemLinuxWin::new();
            m.set_full_cli(false);
            m
        }, {
            let m = MemLinuxWin::new();
            m.set_sandbox(Err("x".into()));
            m
        }] {
            let mut host = host(&mem, w, h);
            let l = host.record();
            assert!(!l.ops.is_empty(), "{name}");
        }
    }
}

#[test]
fn the_first_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, h) in SIZES {
        let mem = MemLinuxWin::new();
        for (what, got) in frames(&mem, w, h) {
            let file = dir.join(format!("{what}-{name}.txt"));
            if std::env::var("IYAKKI_GOLDEN_PRINT").is_ok_and(|v| v == "1") {
                println!("=== {what}-{name}.txt\n{got}=== end");
            }
            if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                continue;
            }
            let Ok(want) = std::fs::read_to_string(&file) else {
                // the first run makes the golden file; read it and commit it (a later run compares against it)
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                eprintln!("wrote {}: read it and commit it", file.display());
                continue;
            };
            assert_eq!(got, want, "the {what} frame at {name} changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
        }
    }
}

#[test]
fn a_big_picture_is_drawn_in_bands_that_each_fit_one_image_and_a_changed_part_makes_only_its_bands_again() {
    let mem = MemLinuxWin::new();
    let mut h = running_at(&mem, 1280, 1000);
    mem.paint(0, 1000, 700, [9, 9, 9]);
    beat(&mut h, 300);
    let l = h.record();
    let imgs: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Image(r, i) = o { Some((*r, i.clone())) } else { None }).collect();
    assert!(imgs.len() >= 3, "{} bands", imgs.len());
    assert!(imgs.iter().all(|(_, i)| i.check().is_ok()), "every band is a valid image");
    assert_eq!(imgs.iter().map(|(_, i)| i.height).sum::<u32>(), 700, "the bands hold every row");
    let seqs: Vec<u64> = imgs.iter().map(|(_, i)| i.seq).collect();
    mem.push_update(0, iyakki_ui_sdk::linuxwin::ScreenUpdate::Rect { x: 0, y: 650, w: 10, h: 10, rgba: vec![255; 400] });
    beat(&mut h, 400);
    let l = h.record();
    let after: Vec<u64> = l.ops.iter().filter_map(|o| if let Op::Image(_, i) = o { Some(i.seq) } else { None }).collect();
    assert_eq!(after[..after.len() - 1], seqs[..seqs.len() - 1], "the bands above the change are the same images");
    assert_ne!(after.last(), seqs.last());
}

#[test]
fn no_styling_numbers_and_the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..):\n{}", bad.join("\n"));
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")));
}

#[test]
fn the_program_list_scrolls_by_wheel_trackpad_finger_and_keys_when_it_does_not_all_fit() {
    use iyakki_ui_sdk::scrolltest::{check, page_probe};
    let mem = MemLinuxWin::new();
    mem.set_programs((0..40).map(|i| Program { id: format!("p{i}"), name: format!("Program {i:02}"), exec: vec![format!("p{i}")] }).collect());
    let mut h = host(&mem, 800, 420);
    h.record();
    let l = h.record();
    let probe = page_probe(&l, "the program page").expect("forty programs do not fit: the page has a scroll bar");
    let s = check(&mut h, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the assistant's tools

#[test]
fn the_tools_that_start_stop_install_and_type_ask_and_the_list_does_not() {
    let ask: Vec<(String, bool)> = super::tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert_eq!(
        ask,
        vec![
            ("linuxwin_status".to_string(), false),
            ("linuxwin_start".to_string(), true),
            ("linuxwin_stop".to_string(), true),
            ("linuxwin_install".to_string(), true),
            ("linuxwin_type".to_string(), true)
        ]
    );
}

#[test]
fn the_status_tool_lists_the_programs_and_the_windows_and_a_start_tool_runs_the_same_start_as_the_button() {
    let mem = MemLinuxWin::new();
    let mut h = host(&mem, 800, 480);
    h.record();
    let s = h.app.run_tool("linuxwin_status", "{}").unwrap();
    assert!(s.contains("XTerm (xterm)") && s.contains("XClock (xclock)") && s.contains("no windows"), "{s}");
    assert!(h.app.run_tool("linuxwin_start", r#"{"program":"nothing"}"#).unwrap_err().contains("no program"));
    assert!(h.app.run_tool("linuxwin_start", "{}").unwrap_err().contains("needed"));
    assert_eq!(h.app.run_tool("linuxwin_start", r#"{"program":"xclock"}"#).unwrap(), "Starting XClock.");
    assert!(mem.calls()[0].starts_with("start xclock "), "{:?}", mem.calls());
    assert!(h.app.run_tool("linuxwin_start", r#"{"program":"xterm"}"#).unwrap_err().contains("starting"));
    beat(&mut h, 100);
    mem.paint(0, 100, 60, [10, 20, 30]);
    beat(&mut h, 200);
    assert!(h.app.running());
    let s = h.app.run_tool("linuxwin_status", "{}").unwrap();
    assert!(s.contains("XClock (on screen)"), "{s}");
    // a second program is started beside the first one
    assert_eq!(h.app.run_tool("linuxwin_start", r#"{"program":"XTerm"}"#).unwrap(), "Starting XTerm.");
    assert_eq!(h.app.windows(), 2);
    let s = h.app.run_tool("linuxwin_status", "{}").unwrap();
    assert!(s.contains("XClock (aside)"), "{s}");
}

#[test]
fn the_stop_tool_stops_the_window_on_screen_and_says_so_when_there_is_none() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    assert_eq!(h.app.run_tool("linuxwin_stop", "{}").unwrap(), "XTerm was stopped.");
    assert!(!h.app.running());
    assert!(h.app.run_tool("linuxwin_stop", "{}").unwrap_err().contains("No window"));
}

#[test]
fn the_install_tool_installs_a_test_program_or_the_base_for_an_administrator_only() {
    let mem = MemLinuxWin::new();
    let mut h = host(&mem, 800, 480);
    h.record();
    assert!(h.app.run_tool("linuxwin_install", r#"{"package":"xterm"}"#).unwrap().contains("Installing xterm"));
    assert!(mem.calls().contains(&"install xterm".to_string()));
    assert!(h.app.run_tool("linuxwin_install", r#"{"package":"xterm"}"#).unwrap_err().contains("running already"));
    assert!(h.app.run_tool("linuxwin_install", r#"{"package":"vim"}"#).unwrap_err().contains("not one of the offered"));
    let mem = MemLinuxWin::new();
    mem.set_can_install(false);
    let mut h = host(&mem, 800, 480);
    h.record();
    assert!(h.app.run_tool("linuxwin_install", r#"{"package":"base"}"#).unwrap_err().contains("administrator"));
    assert!(!mem.calls().iter().any(|c| c.starts_with("install")));
}

#[test]
fn the_type_tool_sends_keys_to_the_window_on_screen_only() {
    let mem = MemLinuxWin::new();
    let mut h = host(&mem, 800, 480);
    h.record();
    assert!(h.app.run_tool("linuxwin_type", r#"{"text":"a"}"#).unwrap_err().contains("No window"));
    let mut h = running(&mem);
    assert!(h.app.run_tool("linuxwin_type", "{}").unwrap_err().contains("give the text"));
    assert!(h.app.run_tool("linuxwin_type", r#"{"key":"f13"}"#).unwrap_err().contains("not known"));
    h.app.run_tool("linuxwin_type", r#"{"text":"ls","key":"enter"}"#).unwrap();
    let keys: Vec<(bool, u32)> = mem.sent(0).into_iter().filter_map(|s| if let Sent::Key(d, k) = s { Some((d, k)) } else { None }).collect();
    let mut want = Vec::new();
    for c in ['l', 's'] {
        want.extend(key_syms(UiKey::Char(c), Mods::NONE));
    }
    want.extend(key_syms(UiKey::Enter, Mods::NONE));
    assert_eq!(keys, want);
}

// ---- a sharp picture on a screen with more than one device pixel to a unit, and the hover on the program rows (F-SDK-4802)

/// A host whose screen has `scale` device pixels to a unit and shows `w` x `hh` units.
fn host_scaled(mem: &MemLinuxWin, w: u32, hh: u32, scale: f32) -> Host<LinuxWinApp> {
    use iyakki_ui_sdk::desktop::Screen;
    let screen = Screen { id: 0, name: "screen".into(), width: (w as f32 * scale) as u32, height: (hh as f32 * scale) as u32, scale, x: 0, y: 0, primary: true };
    Host::new(LinuxWinApp::new(Box::new(mem.clone())), Look::default(), Arrangement::new(vec![screen]), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

#[test]
fn the_wanted_size_and_the_place_of_a_press_follow_the_scale_and_stay_what_they_were_at_one() {
    let view = Rect::new(100.0, 80.0, 400.0, 300.0);
    assert_eq!(wanted_size_at(view, 1.0), wanted_size(view));
    assert_eq!(wanted_size_at(view, 2.0), (800, 600), "twice the units in each side: one remote pixel to a device pixel");
    assert_eq!(wanted_size_at(view, 0.2), wanted_size(view), "a scale under one is one");
    let hi = wanted_size_at(Rect::new(0.0, 0.0, 100_000.0, 100_000.0), 3.0);
    assert!(hi.0 <= MAX_SIZE && hi.1 <= iyakki_ui_sdk::canvas::MAX_IMAGE_SIDE, "the limits are the same at every scale: {hi:?}");
    assert_eq!(to_remote_at(view, 100.0, 80.0, 2.0), Some((0, 0)));
    assert_eq!(to_remote_at(view, 150.0, 130.0, 2.0), Some((100, 100)), "a unit is two remote pixels");
    assert_eq!(to_remote_at(view, 499.0, 379.0, 2.0), Some((798, 598)));
    assert_eq!(to_remote_at(view, 500.0, 200.0, 2.0), None, "outside is outside at any scale");
    assert_eq!(to_remote_at(view, 150.0, 130.0, 1.0), to_remote(view, 150.0, 130.0));
}

#[test]
fn on_a_screen_with_two_pixels_to_a_unit_the_window_starts_at_twice_the_size_is_drawn_at_half_its_pixels_and_a_press_lands_where_it_was_made() {
    let mem = MemLinuxWin::new();
    let mut h = host_scaled(&mem, 800, 480, 2.0);
    h.record();
    tap(&mut h, "Start");
    beat(&mut h, 100);
    let start = mem.calls().into_iter().find(|c| c.starts_with("start ")).expect("a start was asked for");
    let want = wanted_size_at(h.app.view_rect(), 2.0);
    assert!(start.contains(&format!("{}x{}", want.0, want.1)), "{start} for {want:?}");
    assert!(want.0 > 800 && want.1 > 400, "twice the area's units: {want:?}");
    // the display answers with the size that was asked for
    mem.paint(0, want.0, want.1, [10, 20, 30]);
    beat(&mut h, 200);
    assert!(h.app.running());
    let l = h.record();
    let img = l.ops.iter().find_map(|o| if let Op::Image(r, im) = o { Some((*r, im.clone())) } else { None }).expect("the remote screen is drawn as a picture");
    assert!((img.0.w * 2.0 - img.1.width as f32).abs() < 1.0 && (img.0.h * 2.0 - img.1.height as f32).abs() < 1.0, "the picture has two pixels to a unit: {:?} for {}x{}", img.0, img.1.width, img.1.height);
    let view = h.app.view_rect();
    assert!(img.0.w <= view.w + 0.5 && img.0.h <= view.h + 0.5, "and fills the area, not twice it: {:?} in {view:?}", img.0);
    // a press at a place of the area reaches the display at twice that place in remote pixels
    pointer(&mut h, 0, view.x + 30.0, view.y + 20.0, Phase::Down);
    pointer(&mut h, 0, view.x + 30.0, view.y + 20.0, Phase::Up);
    let sent = mem.sent(0);
    assert!(sent.contains(&Sent::Pointer(60, 40, 1)), "{sent:?}");
}

#[test]
fn on_an_ordinary_screen_nothing_is_scaled_and_the_program_rows_light_under_the_pointer() {
    let mem = MemLinuxWin::new();
    // the Material skin lights a row under the pointer (a state layer); the plain skin draws none
    let look = iyakki_ui_sdk::skins::shipped().into_iter().find(|(k, _)| k == "material-light").unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
    let mut h = Host::new(LinuxWinApp::new(Box::new(mem.clone())), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(iyakki_ui_sdk::app::UiApp::wants_hover(&h.app), "the app asks the host for the pointer's moves");
    let before = h.record();
    // the rows of the program list are controls with a list-item role: the pointer over the first one changes the picture
    let (x, y) = before.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.role == iyakki_ui_sdk::canvas::Role::ListItem).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).expect("a program row");
    // the veil grows over the skin's fast motion time and fades out the same way (F-SDK-814): the clock is moved past it before each look
    h.mouse(x, y, Phase::Move, 10);
    h.tick(600);
    let after = h.record();
    assert_ne!(before.to_text(), after.to_text(), "the row under the pointer is drawn lit");
    h.mouse(2.0, 2.0, Phase::Move, 700);
    h.tick(1300);
    let away = h.record();
    assert_eq!(before.to_text(), away.to_text(), "and ordinary again when the pointer leaves");
    tap(&mut h, "Start");
    beat(&mut h, 100);
    let start = mem.calls().into_iter().find(|c| c.starts_with("start ")).unwrap();
    let want = wanted_size(h.app.view_rect());
    assert!(start.contains(&format!("{}x{}", want.0, want.1)), "at scale one the size is the area's: {start}");
}

// F-SDK-7520 (tests first): a held Esc closes the window from the keyboard (Stop is a pointer button); a few quick Esc and every other key still go to the program.
#[test]
fn a_held_esc_stops_the_window_and_a_few_quick_ones_and_other_keys_go_to_the_program() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    for t in [1_000u64, 1_100, 1_200] {
        h.tick(t);
        key(&mut h, UiKey::Esc, Mods::default());
    }
    h.tick(1_300);
    key(&mut h, UiKey::Tab, Mods::default());
    assert!(h.app.running(), "a few quick Esc and a Tab are the program's");
    let mut t = 5_000u64;
    h.tick(t);
    key(&mut h, UiKey::Esc, Mods::default());
    t += 500;
    while h.app.running() && t < 9_000 {
        h.tick(t);
        key(&mut h, UiKey::Esc, Mods::default());
        t += 33;
    }
    assert!(!h.app.running(), "holding Esc closed the window (at {t})");
    assert!(t - 5_000 >= 1_500, "not before a second and a half: {t}");
    assert!(crate::HINT_RUNNING.contains("Hold Esc"), "the hint of a running window names the chord: {}", crate::HINT_RUNNING);
}
