//! The screens lane C2 added, set up and driven the same way for the pane check (every control named, inside the pane, 44 high on touch) and for the golden frames.

use super::more::probe;
use super::*;

/// The names of the screens this lane added.
pub(super) const NEW_SCREENS: [&str; 11] = ["installed-groups", "groups-manager", "probe", "drivers", "driver", "publishers", "job", "job-nocancel", "settings-more", "installed-tags", "detail-locked"];

/// What a screen needs in the port before the app opens.
pub(super) fn prepare(mem: &MemStore, screen: &str) {
    let mut port = mem.clone();
    match screen {
        "installed-groups" | "groups-manager" | "installed-tags" => {
            port.create_group("Work").unwrap();
            port.create_group("Home").unwrap();
            port.move_item("skill:meeting-notes", "g1").unwrap();
            port.set_tags("skill:meeting-notes", "work, notes").unwrap();
            port.set_title("tool:pdf-merge", "Joiner").unwrap();
            port.set_org_view(if screen == "installed-tags" { "" } else { "groups" }).unwrap();
        }
        "probe" => mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json")),
        "drivers" | "driver" => {
            mem.with_drivers();
        }
        "job" => {
            mem.hold_jobs(true);
            mem.set_progress("Reading store.example.test: 120 KB so far");
        }
        "job-nocancel" => mem.set_progress("Replacing the files"),
        "settings-more" => {
            mem.set_official("https://official.example.test/catalog.json");
            mem.set_licence_waiting(true);
        }
        _ => {}
    }
}

/// Step the Installed page's type chip to Drivers (it takes at most seven taps).
pub(super) fn pick_drivers(h: &mut Host<StoreApp>) {
    for _ in 0..8 {
        if h.app.type_filter() == Some("Drivers") {
            return;
        }
        let before = h.app.type_filter();
        let name = format!("Type: {}", before.unwrap_or("All"));
        tap(h, &name);
        if h.app.type_filter() == before {
            // at the largest text the chip can sit under the tabs where a tap does not reach it: the assistant's filter tool is the same chip
            h.app.run_tool("storeapp_filter", r#"{"what":"type","value":"Drivers"}"#).unwrap();
        }
    }
    assert_eq!(h.app.type_filter(), Some("Drivers"));
}

/// Get the app to the screen.
pub(super) fn drive(h: &mut Host<StoreApp>, mem: &MemStore, screen: &str) {
    match screen {
        "installed-groups" | "installed-tags" => {
            tap(h, "Installed");
        }
        "groups-manager" => {
            tap(h, "Installed");
            tap(h, "Manage groups");
        }
        "probe" => {
            tap(h, "Settings");
            tap_far(h, "Add a catalog");
            type_text(h, "Team");
            press(h, UiKey::Enter);
            for _ in 0..8 {
                press(h, UiKey::Backspace);
            }
            type_text(h, "https://team.example.test/catalog.json");
            press(h, UiKey::Enter);
        }
        "drivers" | "driver" => {
            tap(h, "Installed");
            pick_drivers(h);
            if screen == "driver" {
                tap(h, "Wi-Fi card");
            }
        }
        "publishers" => {
            tap(h, "Publishers");
        }
        "job" => {
            open_item(h, "Folder tidy");
            key(h, 'i');
        }
        "job-nocancel" => {
            open_installed(h, "PDF merge");
            key(h, 'u');
            mem.hold_jobs(true);
            key(h, 'y');
        }
        "settings-more" => {
            tap(h, "Settings");
        }
        "detail-locked" => open_item(h, "Night sky"),
        _ => {}
    }
}
