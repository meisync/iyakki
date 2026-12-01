//! The permission layer of the shell: what the table gives an app and what lands in the access log (the layer itself is `iyakki_core_local::osguard`).

use super::*;
use iyakki_core_api::Os;
use std::sync::Arc;
use iyakki_core_fake::FakeOs;

fn guard(tag: &str) -> (OsGuard, Arc<FakeOs>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("iyakki-osguard-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fake = Arc::new(FakeOs::new());
    (OsGuard::over(fake.clone(), &dir), fake, dir)
}

#[test]
fn an_app_gets_what_the_table_gives_it_and_the_decisions_land_in_the_access_log_file() {
    let (g, fake, dir) = guard("table");
    let settings = g.os_for("settings", "admin");
    let other = g.os_for("calc", "admin");
    assert!(settings.audio().set_volume(0, 55).is_ok());
    assert!(other.audio().set_volume(0, 99).is_err(), "an app the table does not name cannot change the volume");
    assert_eq!(fake.audio().volume(0).unwrap().percent, 55);
    assert_eq!(other.sysinfo().cpu_count().unwrap(), 4, "reading is free");
    let all = std::fs::read_to_string(dir.join("access").join("log.jsonl")).unwrap();
    assert!(all.contains("system.volume.set") && all.contains("not_granted") && all.contains("\"calc\""), "{all}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_memory_change_needs_the_person_to_have_pressed_something_first() {
    let (g, fake, dir) = guard("press");
    let m = g.os_for("settings", "admin").memory();
    assert!(m.set_conf_key("zram", Some("on")).unwrap_err().contains("no_card"));
    assert!(fake.memory_fake().calls().is_empty());
    g.card().dispatch(|| m.set_conf_key("zram", Some("on")).unwrap());
    assert_eq!(fake.memory_fake().calls().len(), 1);
    assert!(m.set_conf_key("zram", Some("off")).unwrap_err().contains("no_card"), "the press does not outlive its dispatch");
    let _ = std::fs::remove_dir_all(&dir);
}
