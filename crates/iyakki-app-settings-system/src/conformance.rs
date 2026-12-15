//! The conformance contract of the TIME page port (owner plan "test to beta", lever 2): ONE body of test that states what a person sees when they set the time zone, the clock face
//! and the network time, run against `MemTime` here and against `RealTime` (the person's time settings kept by the shell, over a temporary data folder) in `iyakki-apps`. The harness and its
//! rules are in `iyakki_ui_sdk::conformance`. NOT part of the contract: the sync with a time server and the zone lookup over the network (they need the network, so only the fakes run them).
//! Promises: the zones the machine knows are listed and include the usual ones; fixing a zone shows it on the page and stops the automatic detection; the automatic switch is its
//! own; "use the machine's zone" clears the fixed one; the clock face and the network-time switch are kept; a server name is checked by words (letters, digits, dots, dashes) and a
//! name with spaces or nothing is not valid; a server name is kept as typed.
//! HOW to remove: delete this file, its `mod` line, the `conformance` feature and the dev-dependency.

use crate::ports::TimePort;

fn zone_row(p: &dyn TimePort) -> String {
    p.rows().into_iter().find(|r| r.label == "Time zone").map(|r| r.value).unwrap_or_else(|| panic!("the page has a Time zone row"))
}

/// Run the contract on a port that may write (bare metal or a test machine).
pub fn time_contract(p: &mut dyn TimePort) {
    assert!(p.writable(), "the contract needs a port that may change the machine's settings");
    let zones = p.zone_names();
    assert!(!zones.is_empty(), "the machine knows some zones");
    for z in ["Europe/Berlin", "Asia/Tokyo", "UTC"] {
        assert!(zones.iter().any(|n| n == z), "the zone {z} is among the zones listed: {} listed", zones.len());
    }

    // fixing a zone shows it and stops the automatic detection; the automatic switch is its own
    p.set_zone_auto(true).expect("switch automatic detection on");
    assert!(p.zone_auto(), "automatic detection is on");
    p.set_zone("Asia/Tokyo").expect("fix a zone");
    assert!(!p.zone_auto(), "fixing a zone stops the automatic detection");
    assert!(zone_row(p).contains("Asia/Tokyo"), "the page shows the fixed zone: {:?}", zone_row(p));
    p.set_zone("Europe/Berlin").expect("fix another zone");
    assert!(zone_row(p).contains("Europe/Berlin") && !zone_row(p).contains("Tokyo"), "the page shows the new zone only: {:?}", zone_row(p));
    p.set_zone_auto(false).expect("switch automatic detection off");
    assert!(!p.zone_auto(), "automatic detection is off");
    assert!(zone_row(p).contains("Europe/Berlin"), "switching the detection off keeps the zone that was fixed: {:?}", zone_row(p));
    p.use_machine_zone().expect("use the machine's zone");
    assert!(!p.zone_auto() && zone_row(p).starts_with("the machine's own"), "the machine's own zone is shown: {:?}", zone_row(p));

    // the clock face is the person's own, kept as set
    p.set_clock_face(true, true);
    assert_eq!(p.clock_face(), (true, true), "a 12-hour clock with seconds");
    p.set_clock_face(false, false);
    assert_eq!(p.clock_face(), (false, false), "a 24-hour clock without seconds");

    // the network time: the switch and the server
    p.set_ntp_off(true).expect("switch network time off");
    assert!(p.no_ntp(), "network time is off");
    p.set_ntp_off(false).expect("switch network time on");
    assert!(!p.no_ntp(), "network time is on");
    for good in ["time.example.org", "pool-1.ntp.example"] {
        assert!(p.valid_server(good), "{good} is a valid server name");
    }
    for bad in ["", "has a space", "semi;colon", "http://x"] {
        assert!(!p.valid_server(bad), "{bad:?} is not a valid server name");
    }
    p.set_server("time.example.org").expect("keep a server");
    assert_eq!(p.ntp_server(), "time.example.org", "the server is kept as typed");
    p.set_server("").expect("clear the server");
    assert_eq!(p.ntp_server(), "", "an empty server means the default ones");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::MemTime;

    /// The contract against the in-memory port (the real run is in `iyakki-apps`: `conformance_real`).
    #[test]
    fn the_time_contract_holds_for_the_in_memory_port() {
        time_contract(&mut MemTime::new(true));
    }
}
