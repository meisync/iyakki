//! Tab and F6 visit every control of the pages of this area in the order they are drawn (F-SDK-9909 follow-up, 2026-12-07). No page of this area has a
//! card menu, so there is no Esc-closes-the-menu check here.

use crate::battery::BatteryPanel;
use crate::checkups::CheckupsPanel;
use crate::computer::ComputerPanel;
use crate::crashlog::CrashPanel;
use crate::hostname::HostNamePanel;
use crate::memory::MemoryPanel;
use crate::overview::OverviewPanel;
use crate::ports::*;
use crate::power::PowerPanel;
use crate::radio::RadioPanel;
use crate::startup::StartupPanel;
use crate::time::TimePanel;
use iyakki_settings_panel::cardcheck::assert_walk_in_draw_order;

#[test]
fn tab_and_f6_walk_every_page_of_the_system_area_in_the_order_it_is_drawn() {
    let m = MemOverview::new(true);
    m.set_attention(&[("firewall", "The firewall is open", "Nothing coming in is blocked."), ("time", "The clock looks wrong", "Ask the time server now.")]);
    assert_walk_in_draw_order(OverviewPanel::new(Box::new(m)), "Overview");
    assert_walk_in_draw_order(TimePanel::new(Box::new(MemTime::new(true))), "Time");
    assert_walk_in_draw_order(BatteryPanel::new(Box::new(MemBattery::new(true))), "Battery");
    assert_walk_in_draw_order(PowerPanel::new(Box::new(MemPower::new(true))), "Power");
    assert_walk_in_draw_order(ComputerPanel::new(Box::new(MemComputer::new(true))), "This computer");
    assert_walk_in_draw_order(StartupPanel::new(Box::new(MemStartup::new(true))), "Startup");
    assert_walk_in_draw_order(CrashPanel::new(Box::new(MemCrash::new(true))), "Session log");
    assert_walk_in_draw_order(MemoryPanel::new(Box::new(MemMemory::new(true))), "Memory");
    assert_walk_in_draw_order(RadioPanel::new(Box::new(MemRadio::new(true))), "Radio");
    assert_walk_in_draw_order(CheckupsPanel::new(Box::new(MemCheckups::new())), "Check-ups");
    assert_walk_in_draw_order(HostNamePanel::new(Box::new(MemHostName::new(true))), "Host name");
}
