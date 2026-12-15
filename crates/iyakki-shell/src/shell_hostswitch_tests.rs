//! The host switch in the top bar (D-HOSTSWITCH-1, F-FLEET-48) at the shell level: the chip, the list, the question, the screen of the host on one
//! display and the way back. The fleet is the in-memory port (no network, no core); the displays are the shell's own made-up outputs.
use super::tests::*;
use super::*;
use crate::display::outputs::{DispSpec, DisplayConfig};
use crate::memgate::{MemFacts, GIB};
use iyakki_apps::hostswitch_api::MemMachines;

fn fleet() -> MemMachines {
    let mut f = MemMachines::sample(); // bravo (this one), alpha (up), charlie (not reachable)
    f.list[1].working = true;
    f
}

fn centre(r: R) -> (i32, i32) {
    ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32)
}

fn hit(sh: &Shell, label: &str) -> Option<R> {
    sh.hits().iter().find(|h| h.label == label).map(|h| h.rect)
}

fn press(sh: &mut Shell, g: &mut Gfx, r: R) {
    let (x, y) = centre(r);
    sh.render(g);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    sh.handle(&Event::MouseUp(x, y));
    sh.render(g);
}

fn signed(tag: &str, w: u32, h: u32) -> (Shell, Gfx) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    sh.resize_for_test(w, h);
    let mut g = Gfx::new(w, h);
    sh.render(&mut g);
    sh.hosts_install(Box::new(fleet()), 1);
    sh.render(&mut g);
    (sh, g)
}

#[test]
fn there_is_no_chip_without_a_pair_group_and_a_chip_with_the_computers_name_in_an_app_with_one() {
    let (mut sh, _) = shell_with_users("hs-none");
    login(&mut sh, "root", "rootpass12");
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    sh.hosts_install(Box::new(MemMachines::new(vec![])), 1);
    sh.render(&mut g);
    assert!(hit(&sh, "switch computer").is_none(), "nothing to switch to: no chip");
    let (mut sh, mut g) = signed("hs-chip", 1280, 720);
    assert!(hit(&sh, "switch computer").is_some(), "the home bar has the icon");
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    let chip = hit(&sh, "switch computer").expect("an app's header has the chip");
    assert!(chip.w > 60.0, "icon and name: {chip:?}");
}

#[test]
fn a_tap_on_the_chip_lists_the_computers_master_first_and_a_greyed_one_cannot_be_picked() {
    let (mut sh, mut g) = signed("hs-list", 1280, 720);
    let chip = hit(&sh, "switch computer").unwrap();
    press(&mut sh, &mut g, chip);
    assert!(sh.hosts_open());
    let labels: Vec<String> = sh.hits().iter().map(|h| h.label.clone()).collect();
    let (a, c) = (labels.iter().position(|l| l == "alpha"), labels.iter().position(|l| l.contains("charlie")));
    assert!(a.is_some() && c.is_some(), "{labels:?}");
    // the greyed row is a target that says why; a tap on it asks nothing and keeps the list open
    let why = sh.hits().iter().find(|h| h.label.contains("charlie")).unwrap().rect;
    press(&mut sh, &mut g, why);
    assert!(sh.hosts_open(), "the list stays open");
    assert!(hit(&sh, "Allow").is_none(), "no question for a computer that is not up");
    assert_eq!(sh.screen_name(), "launcher");
    // Esc closes
    sh.handle(&Event::Key(Key::Esc));
    assert!(!sh.hosts_open());
}

#[test]
fn picking_a_host_asks_and_allow_shows_its_screen_and_the_master_row_comes_back_to_what_was_there() {
    let (mut sh, mut g) = signed("hs-pick", 1280, 720);
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    let chip = hit(&sh, "switch computer").unwrap();
    press(&mut sh, &mut g, chip);
    let alpha = hit(&sh, "alpha").unwrap();
    press(&mut sh, &mut g, alpha);
    assert!(hit(&sh, "Allow").is_some() && hit(&sh, "Deny").is_some(), "the hard ask comes first");
    assert_eq!(sh.screen_name(), "app:settings", "nothing changed before the answer");
    let deny = hit(&sh, "Deny").unwrap();
    press(&mut sh, &mut g, deny);
    assert_eq!(sh.screen_name(), "app:settings");
    // the list is still open after a Deny: again, and allow
    assert!(sh.hosts_open());
    let alpha = hit(&sh, "alpha").unwrap();
    press(&mut sh, &mut g, alpha);
    let allow = hit(&sh, "Allow").unwrap();
    press(&mut sh, &mut g, allow);
    sh.handle(&Event::Tick);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:machines", "the host's screen is shown in the Machines pane");
    assert!(!sh.hosts_open(), "one tap switches: the list closed");
    // the chip now names the shown computer; the master's row is the way back, and what was there comes back
    let chip = hit(&sh, "switch computer").expect("the chip stays on the bar");
    press(&mut sh, &mut g, chip);
    let master = sh.hits().iter().find(|h| h.label == "bravo").map(|h| h.rect).expect("the master is the first row");
    press(&mut sh, &mut g, master);
    sh.handle(&Event::Tick);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:settings", "back is the screen the person had");
}

/// KI-5997 (F-FLEET-19): a master asks to see this computer. The chip in the top bar says so with a number, whatever the person is doing, and a tap on it opens the
/// Machines tile (where the card is answered) instead of the list. Nothing is answered by the chip.
#[test]
fn a_master_that_asks_to_see_this_screen_is_on_the_chip_and_a_tap_opens_the_tile_with_the_card() {
    let (mut sh, mut g) = signed("hs-asks", 1280, 720);
    let mut f = fleet();
    f.requests = vec![iyakki_apps::hostswitch_api::MachinesRequest { id: "m1".into(), name: "alpha".into(), fingerprint: "ab12".into() }];
    sh.hosts_install(Box::new(f), 1);
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    g.text_log.clear();
    sh.render(&mut g);
    assert!(g.text_log.iter().any(|t| t.2.contains("1 ask")), "the chip says a computer asks: {:?}", g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>());
    let chip = hit(&sh, "switch computer").unwrap();
    press(&mut sh, &mut g, chip);
    assert_eq!(sh.screen_name(), "app:machines", "the card is in the Machines tile");
    assert!(!sh.hosts_open(), "the list did not open: the person is taken to the card");
}

#[test]
fn the_keyboard_opens_nothing_by_itself_but_works_inside_the_list() {
    let (mut sh, mut g) = signed("hs-keys", 1280, 720);
    let chip = hit(&sh, "switch computer").unwrap();
    press(&mut sh, &mut g, chip);
    sh.handle(&Event::Key(Key::Down));
    sh.handle(&Event::Key(Key::Enter));
    sh.render(&mut g);
    assert!(hit(&sh, "Allow").is_some(), "Enter on alpha asks");
    sh.handle(&Event::Key(Key::Char('y')));
    sh.handle(&Event::Tick);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:machines");
}

#[test]
fn the_list_fits_on_three_screen_sizes() {
    for (w, h) in [(1280u32, 720u32), (1024, 600), (800, 480)] {
        let (mut sh, mut g) = signed(&format!("hs-size-{w}"), w, h);
        let chip = hit(&sh, "switch computer").unwrap();
        press(&mut sh, &mut g, chip);
        for hh in sh.hits().iter().filter(|x| x.label == "alpha" || x.label.contains("charlie") || x.label == "bravo") {
            assert!(hh.rect.x >= 0.0 && hh.rect.y >= 0.0 && hh.rect.x + hh.rect.w <= w as f32 && hh.rect.y + hh.rect.h <= h as f32, "{w}x{h}: {:?} {}", hh.rect, hh.label);
            assert!(hh.rect.h >= 28.0 * w as f32 / 1280.0 * 0.5, "{w}x{h}: row too small {:?}", hh.rect);
        }
    }
}

#[test]
fn with_two_displays_the_host_goes_on_the_display_the_switch_was_used_on_and_the_other_stays() {
    let (mut sh, _) = shell_with_users("hs-two");
    let mut g0 = Gfx::new(1280, 720);
    sh.render(&mut g0);
    login(&mut sh, "root", "rootpass12");
    sh.set_mem_for_test(Some(MemFacts { total: 16 * GIB, available: 12 * GIB }));
    let two = vec![DispSpec { name: "eDP-1".into(), w: 1280, h: 720, x: 0, y: 0 }, DispSpec { name: "HDMI-A-1".into(), w: 1024, h: 600, x: 1280, y: 0 }];
    sh.set_displays(&two, &DisplayConfig::default());
    let mut g1 = Gfx::new(1024, 600);
    sh.hosts_install(Box::new(fleet()), 2);
    sh.display_put_for_test(0, 0, Box::new(crate::apps::sample::SampleTile::new()), PApp::Settings);
    sh.render_display(1, &mut g1);
    sh.render_display(0, &mut g0);
    // the switch is used with the pointer on display 2 (index 1)
    sh.set_pointer_display(1);
    sh.hosts_event(&Event::Tab(hostswitch_impl::TAB_CHIP));
    assert!(sh.hosts_open());
    sh.hosts_event(&Event::Key(Key::Down));
    sh.hosts_event(&Event::Key(Key::Enter));
    sh.hosts_event(&Event::Key(Key::Char('y')));
    assert_eq!(sh.display_titles_for_test(1), vec!["MACHINES"], "the host's screen is on display 2, in the Machines tile (F-FLEET-33)");
    assert_eq!(sh.display_titles_for_test(0), vec!["SAMPLE"], "display 1 keeps what it had (a SAMPLE tile of its own here)");
    // back: display 2 holds what it held before (an empty pane)
    sh.hosts_event(&Event::Tab(hostswitch_impl::TAB_CHIP));
    sh.hosts_event(&Event::Key(Key::Up));
    sh.hosts_event(&Event::Key(Key::Enter));
    assert!(sh.display_titles_for_test(1).iter().all(|t| t != "MACHINES"), "{:?}", sh.display_titles_for_test(1));
}

/// KI-5973: the master picked a host that is not sharing its screen: the master's screen says so in one line, and nothing changed.
#[test]
fn a_host_that_is_not_sharing_is_named_on_the_masters_screen_in_one_line() {
    let (mut sh, mut g) = signed("hs-notshare", 1280, 720);
    let mut f = fleet();
    f.host_not_sharing.push("a".into());
    sh.hosts_install(Box::new(f), 1);
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    let chip = hit(&sh, "switch computer").unwrap();
    press(&mut sh, &mut g, chip);
    let alpha = hit(&sh, "alpha").unwrap();
    press(&mut sh, &mut g, alpha);
    let allow = hit(&sh, "Allow").unwrap();
    press(&mut sh, &mut g, allow);
    sh.render(&mut g);
    assert!(g.text_log.iter().any(|t| t.2.contains("alpha is not sharing its screen")), "the line is drawn: {:?}", g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>());
    assert_eq!(sh.screen_name(), "app:settings", "the master keeps what it had");
}

/// F-FLEET-49: a host shown by chat (`machine_show` with `display` 2) is put on display 2 by the shell on its next look at the fleet, and display 1
/// keeps what it had; the person did not touch the switch.
#[test]
fn a_host_shown_by_chat_with_a_display_named_lands_on_that_display_and_the_other_keeps_what_it_had() {
    let (mut sh, _) = shell_with_users("hs-chat");
    let mut g0 = Gfx::new(1280, 720);
    sh.render(&mut g0);
    login(&mut sh, "root", "rootpass12");
    sh.set_mem_for_test(Some(MemFacts { total: 16 * GIB, available: 12 * GIB }));
    let two = vec![DispSpec { name: "eDP-1".into(), w: 1280, h: 720, x: 0, y: 0 }, DispSpec { name: "HDMI-A-1".into(), w: 1024, h: 600, x: 1280, y: 0 }];
    sh.set_displays(&two, &DisplayConfig::default());
    let mut g1 = Gfx::new(1024, 600);
    let mut f = fleet();
    f.list[1].shown = true;
    f.named_display = Some(1);
    sh.hosts_install(Box::new(f), 2);
    sh.display_put_for_test(0, 0, Box::new(crate::apps::sample::SampleTile::new()), PApp::Settings);
    sh.render_display(1, &mut g1);
    sh.render_display(0, &mut g0);
    assert!(sh.display_titles_for_test(1).iter().all(|t| t != "MACHINES"), "display 2 held no host yet");
    sh.tick += 1000;
    sh.hosts_tick();
    assert_eq!(sh.display_titles_for_test(1), vec!["MACHINES"], "the host's screen is on display 2, in the Machines tile (F-FLEET-33)");
    assert_eq!(sh.display_titles_for_test(0), vec!["SAMPLE"], "display 1 keeps its own tile");
}

/// F-FLEET-33: Control + Alt + S opens the Machines tile from anywhere (a signed-in person), as a tile of its own.
#[test]
fn control_alt_s_opens_the_machines_tile_from_anywhere_and_not_before_sign_in() {
    let (mut sh, _) = shell_with_users("hs-chord-out");
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    sh.handle(&Event::Layout(crate::panes::LayoutKey::Machines));
    assert_eq!(sh.screen_name(), "login", "nobody is signed in: the chord opens nothing");
    let (mut sh, mut g) = signed("hs-chord", 1280, 720);
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    sh.handle(&Event::Layout(crate::panes::LayoutKey::Machines));
    assert_eq!(sh.screen_name(), "app:machines", "from Settings");
    // again with the tile open: it stays the one tile (no second one is stacked)
    sh.handle(&Event::Layout(crate::panes::LayoutKey::Machines));
    assert_eq!(sh.screen_name(), "app:machines");
}

/// F-FLEET-21 (KI-5995): Control + Alt + Home never opens or closes anything on its own: with no Machines tile in front it is nothing, and in front of
/// the tile it is the tile's (the tile's own tests say what it then does).
#[test]
fn control_alt_home_changes_no_screen_by_itself() {
    let (mut sh, mut g) = signed("hs-chord-back", 1280, 720);
    sh.open_for_test(PApp::Settings);
    sh.render(&mut g);
    sh.handle(&Event::Layout(crate::panes::LayoutKey::MachinesBack));
    assert_eq!(sh.screen_name(), "app:settings", "it does not open the Machines tile");
    sh.handle(&Event::Layout(crate::panes::LayoutKey::Machines));
    assert_eq!(sh.screen_name(), "app:machines");
    sh.handle(&Event::Layout(crate::panes::LayoutKey::MachinesBack));
    assert_eq!(sh.screen_name(), "app:machines", "nothing was shown: the tile stays as it was");
}

/// F-FLEET-33: the Machines tile is a real app of the policy (a person's role says whether it opens) with no tile on the home grid.
#[test]
fn the_machines_tile_is_not_on_the_home_grid_but_is_an_app_of_the_policy() {
    assert_eq!(PApp::from_id("machines"), Some(PApp::Machines));
    assert!(crate::shell::tile_group(PApp::Machines).is_none(), "reached by Control + Alt + S and the switch, not by a grid tile");
}

#[test]
fn the_home_bars_icon_carries_the_computers_name_as_a_short_caption_and_never_outside_its_box() {
    let (mut sh, mut g) = signed("hs-caption", 1280, 720);
    g.text_log.clear();
    sh.render(&mut g);
    let chip = hit(&sh, "switch computer").expect("the home bar has the icon");
    let want = iyakki_apps::hostswitch_api::chip_text("bravo", 7);
    let line = g.text_log.iter().find(|(_, _, t)| *t == want).unwrap_or_else(|| panic!("caption {want:?} not drawn: {:?}", g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>()));
    assert!(line.0 >= chip.x - 1.0 && line.0 <= chip.x + chip.w, "caption starts inside the icon's box: {line:?} in {chip:?}");
    assert!(line.1 >= chip.y && line.1 <= chip.y + chip.h, "caption is inside the icon's box: {line:?} in {chip:?}");
    // a long name is cut with an ellipsis, not run on
    assert!(iyakki_apps::hostswitch_api::chip_text("a-very-long-computer-name", 7).chars().count() <= 7);
}
