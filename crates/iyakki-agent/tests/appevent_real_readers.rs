// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! F-SDK-210 against the real kernel of this computer: the readers that feed `power.source`, `power.battery_low`, `memory.pressure` and
//! `thermal.changed` (the battery code over the real `/sys`, the real `/proc/pressure/memory`, the real processor heat counters) are run
//! as the core's own `real_inputs` machine closure runs them, and the watch that turns two looks into events is fed two real looks.
//! A computer at rest announces nothing between two looks. Not covered: a change of the adapter or the battery (a laptop and a person's
//! hand), a real change of memory pressure, a processor that slows down for heat.

use iyakki_agent::appevent_sources::{memory_level, throttle_total, MachineFacts, MachineWatch};
use std::path::Path;

/// One look at the real machine, the same calls as the machine closure of `real_inputs`.
fn look() -> MachineFacts {
    let r = iyakki_battery::read(&iyakki_battery::BatteryEnv::real());
    MachineFacts {
        ac: r.ac_online,
        percent: r.percent.map(|p| p.round() as u32),
        discharging: r.status == iyakki_battery::Status::Discharging,
        memory: memory_level(&iyakki_core_local::machinefacts::memory_pressure()).to_string(),
        throttle: throttle_total(Path::new("/sys")),
    }
}

#[test]
fn the_real_readers_give_the_machines_words_and_two_looks_of_a_quiet_computer_announce_nothing() {
    let have = Path::new("/proc/pressure/memory").exists() && Path::new("/sys/class/power_supply").exists();
    if !iyakki_testkit::require_or_skip("a Linux kernel with /proc/pressure/memory and /sys/class/power_supply", have) {
        return;
    }
    // the real pressure file is the kernel's text, and the level is one of the three words
    let text = std::fs::read_to_string("/proc/pressure/memory").unwrap();
    assert!(text.starts_with("some avg10="), "{text}");
    let first = look();
    assert!(["normal", "high", "critical"].contains(&first.memory.as_str()), "{first:?}");
    // the adapter and the battery as /sys lists them: a charge is a percent, a computer without a battery has none
    let has_battery = std::fs::read_dir("/sys/class/power_supply").unwrap().flatten().any(|e| std::fs::read_to_string(e.path().join("type")).map(|t| t.trim() == "Battery").unwrap_or(false));
    assert_eq!(first.percent.is_some(), has_battery, "{first:?}");
    assert!(first.percent.is_none_or(|p| p <= 100));
    // the watch: the first look only remembers; a second one of a computer that did nothing says nothing about power or heat
    let mut w = MachineWatch::default();
    assert!(w.observe(first.clone()).is_empty());
    let again = look();
    let said: Vec<&str> = w.observe(again.clone()).iter().map(|(n, _)| *n).collect();
    let moved = again.ac != first.ac || again.memory != first.memory || again.throttle != first.throttle;
    assert_eq!(said.is_empty(), !moved, "events {said:?} between {first:?} and {again:?}");
    // a change that did happen is announced under its own name: the real look with the adapter plugged in, then pulled (this computer may report none)
    let (mut plugged, mut pulled) = (again.clone(), again);
    plugged.ac = Some(true);
    pulled.ac = Some(false);
    let mut w2 = MachineWatch::default();
    w2.observe(plugged);
    assert_eq!(w2.observe(pulled).iter().map(|(n, _)| *n).collect::<Vec<_>>(), ["power.source"]);
}
