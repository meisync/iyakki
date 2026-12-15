//! The chat tools of the Host files app and its drop overlay (F-SDK-921): which tools ask, that none works before the person accepted what host files
//! allows, that nothing is ever replaced by a tool, and what the overlay shows at three sizes. A submodule of the app's tests: the helpers are the parent's.

use super::*;
use crate::tool_specs;

fn call(a: &mut T, tool: &str, args: &str) -> Result<String, String> {
    a.run_tool(tool, args)
}

#[test]
fn the_tools_that_look_into_the_computer_or_change_something_ask_and_the_two_reads_of_what_is_already_shared_do_not() {
    let specs = tool_specs();
    let names: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(names, [("hostfiles_shares_list", false), ("hostfiles_copy_status", false), ("hostfiles_browse", true), ("hostfiles_import", true), ("hostfiles_save", true)]);
    assert!(!specs.iter().any(|t| t.name.contains("write") || t.name.contains("replace") || t.name.contains("consent")), "writing on, replacing and the consent are the person's own, on screen");
}

#[test]
fn no_tool_looks_or_changes_anything_before_the_person_accepted_what_host_files_allows() {
    let fresh = MemHostFiles::without_consent();
    let mut a = app(&fresh);
    for (tool, args) in [("hostfiles_browse", "{}"), ("hostfiles_import", "{\"path\":\"/host/Documents/a.csv\"}"), ("hostfiles_save", "{\"name\":\"x.txt\",\"text\":\"t\"}")] {
        let e = call(&mut a, tool, args).unwrap_err();
        assert!(e.contains("not yet accepted what host files allows"), "{tool}: {e}");
    }
    assert!(!fresh.consented_now(), "a tool never gives the consent");
    assert!(fresh.audit().is_empty() && fresh.dest_names().is_empty());
    // the computer is not there at all (the OS image): the same sentence as the screen
    let off = MemHostFiles::unavailable();
    let mut a = app(&off);
    assert_eq!(call(&mut a, "hostfiles_browse", "{}").unwrap_err(), UNAVAILABLE_SENTENCE);
    assert_eq!(call(&mut a, "hostfiles_shares_list", "{}").unwrap_err(), UNAVAILABLE_SENTENCE);
}

#[test]
fn the_shares_and_the_listing_of_a_folder_are_read_without_hidden_folders() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert_eq!(call(&mut a, "hostfiles_shares_list", "{}").unwrap(), "No folder of the computer is shared.");
    call(&mut a, "hostfiles_import", "{\"path\":\"/host/Music/Album\",\"how\":\"link\"}").unwrap();
    let list = call(&mut a, "hostfiles_shares_list", "{}").unwrap();
    assert!(list.starts_with("host:") && list.contains("read-only") && list.contains("/host/Music/Album"), "{list}");
    let l = call(&mut a, "hostfiles_browse", "{}").unwrap();
    assert!(l.contains("Documents/") && l.contains("Music/") && !l.contains(".ssh") && !l.contains("etc"), "{l}");
    let l = call(&mut a, "hostfiles_browse", "{\"dir\":\"/host/Documents\"}").unwrap();
    assert!(l.contains("a.csv") && l.contains("b.txt"), "{l}");
}

#[test]
fn an_import_copies_through_the_same_steps_as_the_screen_and_never_replaces_a_file() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    let said = call(&mut a, "hostfiles_import", "{\"path\":\"/host/Documents/a.csv\"}").unwrap();
    assert!(said.starts_with("Copying 1 file"), "{said}");
    assert!(a.is_running(), "the screen shows the copy as it does for a button");
    assert_eq!(mem.started()[0].1, OnExists::Fail);
    settle(&mut a);
    assert_eq!(mem.dest_names(), ["a.csv"]);
    assert!(mem.audit_actions().contains(&"host.import".to_string()), "{:?}", mem.audit_actions());
    assert_eq!(call(&mut a, "hostfiles_copy_status", "{}").unwrap(), "No copy is running.");
    // the same file again: refused in words, nothing was copied, nothing replaced
    mem.put_dest("a.csv", "mine");
    let e = call(&mut a, "hostfiles_import", "{\"path\":\"/host/Documents/a.csv\"}").unwrap_err();
    assert!(e.contains("a.csv already exists") && e.contains("a tool never replaces a file"), "{e}");
    assert_eq!(mem.dest_text("a.csv").as_deref(), Some("mine"));
    // keep both: the new one gets a number, the old one stays
    call(&mut a, "hostfiles_import", "{\"path\":\"/host/Documents/a.csv\",\"keep_both\":true}").unwrap();
    settle(&mut a);
    assert_eq!(mem.dest_text("a.csv").as_deref(), Some("mine"));
    assert_eq!(mem.dest_names().len(), 2, "{:?}", mem.dest_names());
    assert_eq!(mem.started().last().map(|s| s.1), Some(OnExists::KeepBoth));
    assert!(!mem.started().iter().any(|s| s.1 == OnExists::Replace), "a tool has no way to replace");
}

#[test]
fn a_folder_is_copied_or_linked_read_only_and_a_path_outside_the_home_or_a_file_link_is_refused() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert!(call(&mut a, "hostfiles_import", "{\"path\":\"/host/Documents/a.csv\",\"how\":\"link\"}").unwrap_err().contains("Only a folder can be linked"));
    assert!(call(&mut a, "hostfiles_import", "{\"path\":\"/host/Documents\",\"how\":\"mount\"}").unwrap_err().contains("copy or link"));
    assert!(call(&mut a, "hostfiles_import", "{\"path\":\"/etc/passwd\"}").is_err());
    assert!(call(&mut a, "hostfiles_import", "{}").is_err());
    let said = call(&mut a, "hostfiles_import", "{\"path\":\"/host/Small\",\"how\":\"link\"}").unwrap();
    assert!(said.contains("(read-only)"), "{said}");
    assert!(mem.shared().iter().all(|m| !m.write), "a tool never turns writing on");
    assert_eq!(a.take_outcomes().len(), 1);
    let said = call(&mut a, "hostfiles_import", "{\"path\":\"/host/Small\"}").unwrap();
    settle(&mut a);
    assert!(said.starts_with("Copying 2 files"), "{said}");
    assert_eq!(mem.dest_names().len(), 2);
}

#[test]
fn a_save_puts_text_or_an_account_file_on_the_computer_under_a_plain_name_and_never_replaces() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert_eq!(call(&mut a, "hostfiles_save", "{\"name\":\"note.txt\",\"text\":\"hello\"}").unwrap(), "Saved /host/note.txt.");
    assert_eq!(mem.host_text("/host/note.txt").as_deref(), Some("hello"));
    assert!(mem.audit_actions().contains(&"host.export".to_string()));
    // the name is taken: refused in the screen's words, the file is as it was
    let e = call(&mut a, "hostfiles_save", "{\"name\":\"note.txt\",\"text\":\"other\"}").unwrap_err();
    assert!(e.contains("already exists") && e.contains("nothing was replaced"), "{e}");
    assert_eq!(mem.host_text("/host/note.txt").as_deref(), Some("hello"));
    assert!(mem.audit_actions().contains(&"host.export.refused".to_string()));
    // an account file into a folder
    mem.put_dest("report.csv", "a,b");
    assert_eq!(call(&mut a, "hostfiles_save", "{\"name\":\"report.csv\",\"from\":\"report.csv\",\"dir\":\"/host/Documents\"}").unwrap(), "Saved /host/Documents/report.csv.");
    // not a plain name, both sources, no source, a folder outside the home
    for bad in ["{\"name\":\"../x\",\"text\":\"t\"}", "{\"name\":\".hidden\",\"text\":\"t\"}", "{\"name\":\"x\"}", "{\"name\":\"x\",\"text\":\"t\",\"from\":\"y\"}", "{\"name\":\"x\",\"text\":\"t\",\"dir\":\"/etc\"}"] {
        assert!(call(&mut a, "hostfiles_save", bad).is_err(), "{bad}");
    }
    assert!(call(&mut a, "nothing", "{}").is_err() && call(&mut a, "hostfiles_browse", "not json").is_err());
}

#[test]
fn a_read_only_share_is_not_written_to_by_a_save() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    call(&mut a, "hostfiles_import", "{\"path\":\"/host/Small\",\"how\":\"link\"}").unwrap();
    let e = call(&mut a, "hostfiles_save", "{\"name\":\"x.txt\",\"text\":\"t\",\"dir\":\"/host/Small\"}").unwrap_err();
    assert!(e.contains("read-only"), "{e}");
    assert!(mem.host_text("/host/Small/x.txt").is_none());
}

#[test]
fn the_drop_overlay_says_where_the_drop_goes_while_files_are_over_the_window_and_gives_the_screen_back_after() {
    for (name, w, h) in SIZES {
        let mem = MemHostFiles::example();
        let mut a = host_of(app(&mem), w, h);
        let quiet = a.record();
        assert!(!has_text(&quiet, "Drop to import"));
        a.set_drop_hover(true);
        let over = a.record();
        assert!(has_text(&over, "Drop to import into"), "{:?}", over.texts());
        assert_eq!(over.a11y().len(), quiet.a11y().len(), "the overlay adds no control");
        golden(&format!("drop-{name}"), &over.to_text());
        a.set_drop_hover(false);
        assert_eq!(a.record().to_text(), quiet.to_text());
    }
}

#[test]
fn the_overlay_draws_over_a_dialog_too_and_the_material_skins_draw_it_from_their_tokens() {
    use iyakki_ui_sdk::skins::shipped;
    let mem = MemHostFiles::without_consent();
    let mut a = app(&mem);
    a.set_drop_hover(true);
    assert!(has_text(&a.record(), "Drop to import"), "over the first-use question");
    for key_name in ["material-light", "material-dark"] {
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mut t = T { h: Host::new(HostFilesApp::new(Box::new(MemHostFiles::example())), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())) };
        t.set_drop_hover(true);
        golden(&format!("drop-{key_name}-tablet"), &t.record().to_text());
    }
}

#[test]
fn the_host_tells_the_app_through_the_trait_and_the_app_says_it_draws_its_own_overlay() {
    let mem = MemHostFiles::example();
    let mut a = app(&mem);
    assert!(UiApp::drop_hover(&mut a.h.app, true), "the app answers that it draws the overlay, so a shell draws none");
    assert!(has_text(&a.record(), "Drop to import into"));
    assert!(UiApp::drop_hover(&mut a.h.app, false));
    assert!(!has_text(&a.record(), "Drop to import"));
}
