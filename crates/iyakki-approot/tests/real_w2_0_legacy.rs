//! Test 70, wave 2 slice 0 (2026-12-16), F-SDK-9401: the table of the old places run for REAL. Every place of the table is made on the disk as the old app wrote it
//! (a folder with a file, or one file), the real migration runner moves each app's places one by one with a real snapshot, a machine file is never moved, a rollback
//! puts the very bytes back, and each place's fixed words are looked for in the SOURCE of the other crates (the loaders the table was read from). Not covered: an app
//! actually writing through its root after the move, an image upgrade on a device.
//! To remove: delete this file.

use std::path::Path;

use iyakki_approot::{legacy_places, Roots};


/// Make the place as the old app left it, with distinct bytes so a mix-up is seen.
fn make(path: &Path, seed: u8) {
    if path.extension().is_some_and(|e| e == "json") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![seed; 7]).unwrap();
    } else {
        std::fs::create_dir_all(path.join("sub")).unwrap();
        std::fs::write(path.join("a.dat"), vec![seed; 5]).unwrap();
        std::fs::write(path.join("sub/b.dat"), vec![seed; 3]).unwrap();
    }
}

#[test]
fn every_old_place_of_the_table_is_moved_by_the_real_runner_one_per_app_and_run_machine_files_stay_and_a_rollback_gives_the_bytes_back() {
    let root = iyakki_testkit::TestRoot::new("w20leg-run");
    let data = root.path().to_path_buf();
    let uhome = data.join("home").join("amy");
    std::fs::create_dir_all(&uhome).unwrap();
    let table = legacy_places(&data, &uhome, "amy");
    for (i, l) in table.iter().enumerate() {
        make(&l.path, i as u8 + 1);
    }
    let roots = Roots::new(&uhome);
    let apps: Vec<&str> = {
        let mut a: Vec<&str> = table.iter().map(|l| l.app).collect();
        a.sort();
        a.dedup();
        a
    };
    let found = roots.elsewhere(&table);
    assert_eq!(found.len(), table.len(), "every place holds data now");
    let stay: Vec<&str> = table.iter().filter(|l| l.need.contains(" stay")).map(|l| l.app).collect();
    assert_eq!(stay, ["browser", "flows", "dash", "tales", "workspaces", "firewall", "settings"], "the downloads and the person's own folders of the home stay, and the two machine files stay");

    // run until nothing more moves; each run moves one place per app, and the next only after the person confirmed the snapshot
    let mut moved_places = 0;
    for _round in 0..8 {
        let r = roots.migrate_ready(&table, &apps);
        if r.is_empty() {
            break;
        }
        for (app, res) in r {
            let m = res.unwrap_or_else(|e| panic!("{app}: {e}"));
            assert!(m.files >= 1 && m.bytes >= 5, "{app}: {m:?}");
            assert!(roots.snapshot_exists(app), "{app}: a snapshot waits for the person's answer");
            moved_places += 1;
        }
        // before the answer, a second run moves nothing of those apps
        assert!(roots.migrate_ready(&table, &apps).is_empty());
        for app in &apps {
            let _ = roots.confirm(app);
        }
    }
    assert_eq!(moved_places, table.len() - stay.len(), "every movable place moved exactly once");
    // what is still elsewhere is exactly the places marked as staying, byte for byte
    let left: Vec<&str> = roots.elsewhere(&table).iter().map(|f| f.app).collect();
    assert_eq!(left, stay);
    assert_eq!(std::fs::read(data.join("firewall.json")).unwrap().len(), 7);
    // the moved bytes are in the app's own root, in the standard folder the table named
    let radio = table.iter().find(|l| l.app == "radio").unwrap();
    let in_root = roots.root_of("radio").unwrap().dir().join(radio.folder).join("radio-amy.json");
    assert_eq!(std::fs::read(&in_root).unwrap().len(), 7, "{in_root:?}");
    assert!(!radio.path.exists(), "the old file is gone after the move");

    // a rollback: make the place again, migrate, roll back, same bytes at the old place and nothing left in the root
    make(&radio.path, 99);
    roots.migrate("radio", &radio.path, radio.folder).expect_err("the same name is already in the app's folder, so the move is refused");
    std::fs::remove_file(&in_root).unwrap();
    roots.migrate("radio", &radio.path, radio.folder).unwrap();
    assert!(!radio.path.exists() && in_root.exists());
    roots.rollback("radio").unwrap();
    assert_eq!(std::fs::read(&radio.path).unwrap(), vec![99u8; 7]);
    assert!(!in_root.exists() && !roots.snapshot_exists("radio"));
}

#[test]
fn the_fixed_words_of_each_old_place_are_found_in_the_source_of_the_loaders_outside_the_table() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut sources = String::new();
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        if c.file_name().to_string_lossy().starts_with("iyakki-approot") {
            continue;
        }
        let mut stack = vec![c.path().join("src")];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    sources.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
                }
            }
        }
    }
    assert!(sources.len() > 5_000_000, "the real source tree was read: {} bytes", sources.len());
    let data = Path::new("/d");
    for l in legacy_places(data, data, "amy") {
        let rel = l.path.strip_prefix(data).unwrap().to_string_lossy().replace("amy", "{u}");
        // the longest fixed piece of the place, without the person's name and the ending
        let word = rel.split(['/', '{', '}']).map(|s| s.trim_end_matches(".json").trim_end_matches('-')).max_by_key(|s| s.len()).unwrap().to_string();
        assert!(word.len() >= 2 && sources.contains(&word), "{}: `{word}` (from `{rel}`) is named nowhere in the source of the other crates", l.app);
    }
}
