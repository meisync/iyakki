//! The tests of what lane C2 added to STORE (rows F-SDK-1081, 1082, 1085, 1562, 1563 and the fixes of KI-1721 and KI-1722): the person's own titles, tags and groups, the grouped views, the
//! Updates and Tag chips, the rating, Buy, Open, the remembered store, the Publishers page, the jobs with their progress line and Cancel, the key check of a store added by address, the rest
//! of Settings (sticks, publish target, install from a file, the licence from the clipboard and the one that waits), the Drivers page, and the chat tools. They run over `MemStore`.

use super::screens::pick_drivers;
use super::*;
use iyakki_ui_sdk::store::{DriverFrom, StoreJob, StoreProbe};

pub(super) fn probe(name: &str, address: &str) -> StoreProbe {
    StoreProbe { name: name.into(), address: address.into(), trust: "Not vouched for by IYAKKI: Team CA. Add it only if you know who runs it.".into(), entries: 12, serial: 7, fingerprint: "AB12 CD34 EF56 AB12 CD34 EF56 AB12 CD34".into(), tls: String::new() }
}

fn tick(h: &mut Host<StoreApp>) {
    h.event(&UiEvent::Tick);
}

/// Clear the searches of the lists (Esc clears a search before it leaves).
fn clear_searches(h: &mut Host<StoreApp>) {
    while !h.app.installed_search().is_empty() || !h.app.search().is_empty() {
        press(h, UiKey::Esc);
    }
}

/// Type into the focused field after taking out what was there.
fn retype(h: &mut Host<StoreApp>, old_len: usize, text: &str) {
    for _ in 0..old_len {
        press(h, UiKey::Backspace);
    }
    type_text(h, text);
}

// ---- own titles, tags and groups (F-SDK-1563)

#[test]
fn a_title_of_the_persons_own_shows_in_the_list_and_the_page_the_search_finds_it_and_an_empty_one_takes_it_away() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    open_item(&mut h, "Folder tidy");
    tap(&mut h, "Rename");
    assert!(h.app.form_open());
    type_text(&mut h, "My sorter");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open());
    assert_eq!(h.app.org().alias_of("tool:folder-tidy"), Some("My sorter"));
    assert!(has_text(&h.record(), "My sorter") && has_text(&h.record(), "Your title: My sorter"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    clear_searches(&mut h);
    let l = h.record();
    assert!(has_control(&l, "My sorter") && !has_control(&l, "Folder tidy"), "{:?}", names(&l));
    type_text(&mut h, "sorter");
    assert_eq!(h.app.shown(), ["My sorter"], "the search finds the item by the title the person gave it");
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "My sorter");
    tap(&mut h, "Rename");
    retype(&mut h, 9, "");
    press(&mut h, UiKey::Enter);
    assert!(h.app.org().alias_of("tool:folder-tidy").is_none() && has_text(&h.record(), "Folder tidy"));
}

#[test]
fn a_title_that_is_too_long_keeps_the_form_and_says_so_and_the_port_refuses_an_item_it_does_not_know() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    tap(&mut h, "Rename");
    type_text(&mut h, &"x".repeat(60));
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open() && has_text(&h.record(), "A title is at most 40 characters"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(mem.clone().set_title("skill:nothing", "x").unwrap_err().contains("not in the catalogs"));
}

#[test]
fn tags_are_kept_for_the_item_found_by_search_and_narrow_the_installed_list_by_the_tag_chip() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Tags");
    type_text(&mut h, "work, Big Files");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.org().tags_of("skill:meeting-notes"), ["big-files", "work"]);
    assert!(has_text(&h.record(), "Tags: #big-files #work"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    clear_searches(&mut h);
    assert!(has_control(&h.record(), "Tag: All"));
    type_text(&mut h, "big-files");
    assert_eq!(h.app.installed_shown(), ["Meeting notes"], "the search also reads the tags");
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Tag: All");
    assert_eq!(h.app.installed_shown(), ["Meeting notes"]);
    tap(&mut h, "Tag: big-files");
    tap(&mut h, "Tag: work");
    assert_eq!(h.app.installed_shown().len(), 2, "the chip steps round to all");
}

#[test]
fn more_tags_than_an_item_may_have_are_refused_in_words() {
    let mem = MemStore::demo();
    let mut port = mem.clone();
    let err = port.set_tags("skill:meeting-notes", "a,b,c,d,e,f,g,h,i").unwrap_err();
    assert!(err.contains("at most 8"), "{err}");
    assert!(port.set_tags("skill:meeting-notes", "a,b").unwrap().contains("2 tags"));
    assert!(port.set_tags("skill:meeting-notes", "").unwrap().contains("gone"));
}

#[test]
fn groups_are_made_named_filled_folded_recoloured_and_deleted_and_the_grouped_list_shows_headings_with_counts() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    assert!(h.app.installed_headings().is_empty(), "the list is flat to begin with");
    tap(&mut h, "View: Flat");
    assert_eq!(h.app.org().view, "groups");
    assert_eq!(h.app.installed_headings(), ["Ungrouped"]);
    tap(&mut h, "New group");
    type_text(&mut h, "Work");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.org().groups.len(), 1);
    assert_eq!(h.app.installed_headings(), ["Work", "Ungrouped"]);
    // an item goes into the group by the Group button's form
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Group");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.org().group_of("skill:meeting-notes").map(|g| g.name.as_str()), Some("Work"));
    assert!(has_text(&h.record(), "Group: Work"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    clear_searches(&mut h);
    // the heading carries its count and folds what is under it
    assert!(has_control(&h.record(), "Meeting notes"));
    tap(&mut h, "Work");
    assert!(h.app.org().groups[0].collapsed);
    assert!(!has_control(&h.record(), "Meeting notes") && has_control(&h.record(), "PDF merge"), "{:?}", names(&h.record()));
    tap(&mut h, "Work");
    assert!(has_control(&h.record(), "Meeting notes"));
    // the manager renames, recolours, folds and deletes
    tap(&mut h, "Manage groups");
    assert!(matches!(h.app.view_state(), View::Groups));
    let colour = h.app.org().groups[0].colour;
    tap(&mut h, "Colour of Work");
    assert_ne!(h.app.org().groups[0].colour, colour);
    tap(&mut h, "Rename Work");
    type_text(&mut h, "s");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.org().groups[0].name, "Works");
    tap(&mut h, "Fold Works");
    assert!(h.app.org().groups[0].collapsed);
    tap(&mut h, "Delete Works");
    assert!(h.app.asking_to_remove() || calls_with(&mem, "delete_group").is_empty());
    tap_last(&mut h, "Delete");
    assert!(h.app.org().groups.is_empty() && h.app.org().group_of("skill:meeting-notes").is_none(), "its items are ungrouped, not removed");
    assert_eq!(h.app.installed().len(), 2);
}

#[test]
fn a_group_needs_a_name_that_is_not_taken_and_the_port_says_so() {
    let mem = MemStore::demo();
    let mut port = mem.clone();
    assert!(port.create_group("  ").unwrap_err().contains("needs a name"));
    port.create_group("Work").unwrap();
    assert!(port.create_group("work").unwrap_err().contains("already a group"));
    assert!(port.create_group("Ungrouped").is_err());
    assert!(port.rename_group("g9", "x").unwrap_err().contains("no such group"));
    assert!(port.move_item("skill:meeting-notes", "g9").is_err());
    for i in 0..40 {
        let _ = port.create_group(&format!("G{i}"));
    }
    assert_eq!(port.org().groups.len(), 32, "the limit is said, not silent");
    assert!(port.create_group("one more").unwrap_err().contains("at most 32"));
}

#[test]
fn the_installed_list_groups_by_category_type_and_catalog_with_headings_that_fold() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    tap(&mut h, "View: Flat");
    assert_eq!(h.app.org().view, "groups");
    tap(&mut h, "View: My groups");
    assert_eq!(h.app.installed_headings(), ["Uncategorised"], "neither item has a category");
    tap(&mut h, "View: Category");
    assert_eq!(h.app.installed_headings(), ["Apps", "Skills"]);
    tap(&mut h, "View: Type");
    assert_eq!(h.app.installed_headings(), ["Main catalog"]);
    // a plain heading folds in the app
    tap(&mut h, "Main catalog");
    assert!(h.app.installed_shown().is_empty());
    tap(&mut h, "Main catalog");
    assert_eq!(h.app.installed_shown().len(), 2);
    tap(&mut h, "View: Catalog");
    assert_eq!(h.app.org().view, "", "the chip steps back to flat");
    assert!(h.app.installed_headings().is_empty());
}

#[test]
fn the_updates_chip_keeps_only_what_has_an_update() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    assert!(has_control(&h.record(), "Updates: 1"));
    tap(&mut h, "Updates: 1");
    assert_eq!(h.app.installed_shown(), ["PDF merge"]);
    tap(&mut h, "Updates: 1");
    assert_eq!(h.app.installed_shown().len(), 2);
}

#[test]
fn open_asks_the_shell_to_open_an_installed_app_and_says_so_when_there_is_nowhere_to_open_it() {
    let mem = MemStore::demo();
    mem.set_open("meeting-notes", "notes", "meeting-notes");
    let mut h = host(&mem, 1280, 1000);
    open_installed(&mut h, "PDF merge");
    assert!(!has_control(&h.record(), "Open"));
    key(&mut h, 'o');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("nowhere to open")));
    press(&mut h, UiKey::Esc);
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Open");
    assert_eq!(h.app.take_request(), Some(("notes".to_string(), "meeting-notes".to_string())));
    assert_eq!(h.app.take_request(), None, "a request is taken once");
}

// ---- rating, Buy, the remembered store, the filters and Publishers

#[test]
fn a_rating_is_private_stars_and_a_comment_the_same_star_again_takes_it_away_and_a_password_is_refused() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    open_item(&mut h, "Folder tidy");
    tap_far(&mut h, "4 stars");
    assert_eq!(h.app.rating.as_ref().map(|r| r.stars), Some(4));
    assert!(has_text(&h.record(), "Private: it stays on this computer"), "{:?}", h.record().texts());
    tap_far(&mut h, "Comment");
    type_text(&mut h, "my password is hunter2");
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open() && has_text(&h.record(), "cannot hold a password"), "{:?}", h.record().texts());
    retype(&mut h, 22, "Sorts well");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open());
    assert_eq!(h.app.rating.as_ref().map(|r| r.comment.as_str()), Some("Sorts well"));
    tap_far(&mut h, "4 stars");
    assert_eq!(h.app.rating.as_ref().map(|r| r.stars), Some(0), "the same number again takes the stars away");
    tap_far(&mut h, "Forget my rating");
    assert!(h.app.rating.is_none());
}

#[test]
fn buy_opens_the_sellers_page_through_the_shell_only_for_a_paid_locked_app() {
    let mem = MemStore::demo();
    mem.set_buy("night-sky", "https://seller.example.test/checkout?app=night-sky");
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Night sky");
    tap(&mut h, "Buy");
    assert_eq!(h.app.take_request(), Some(("browser".to_string(), "https://seller.example.test/checkout?app=night-sky".to_string())));
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("never sees the payment")));
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "Folder tidy");
    assert!(!has_control(&h.record(), "Buy"));
    key(&mut h, 'b');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("only for a paid app")));
    assert_eq!(h.app.take_request(), None);
}

#[test]
fn the_chosen_store_is_remembered_for_the_person_and_the_next_start_shows_it() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Store: All");
    assert_eq!(h.app.store_pick(), "main");
    let h2 = host(&mem, 800, 480);
    assert_eq!(h2.app.store_pick(), "main", "the second start shows the store that was chosen last");
    assert!(h2.app.items().iter().all(|i| i.source != "work"));
}

#[test]
fn discover_has_headings_that_fold_and_a_category_chip_and_the_publishers_page_filters_by_publisher() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    assert_eq!(h.app.headings(), ["Featured", "New", "All apps"]);
    tap(&mut h, "All apps");
    assert!(!has_control(&h.record(), "Meeting notes") && has_control(&h.record(), "Report writer"));
    tap(&mut h, "All apps");
    assert!(has_control(&h.record(), "Meeting notes"));
    // the category chip steps over the catalogs' categories
    tap(&mut h, "Category: All");
    assert_eq!(h.app.shown(), ["Folder tidy"], "Files comes first");
    tap(&mut h, "Category: Files");
    assert_eq!(h.app.shown(), ["Report writer"]);
    tap(&mut h, "Category: Writing");
    assert_eq!(h.app.shown().len(), 7);
    // Publishers lists who the apps are from; a tap shows only theirs
    tap(&mut h, "Publishers");
    assert_eq!(h.app.section(), Section::Publishers);
    assert!(h.app.publishers_shown().iter().any(|p| p.name == "Acme Labs" && p.apps == 2));
    tap(&mut h, "Acme Labs");
    assert_eq!(h.app.section(), Section::Discover);
    assert_eq!(h.app.shown(), ["Folder tidy", "PDF merge"]);
    tap(&mut h, "Publisher: Acme Labs");
    assert_eq!(h.app.shown().len(), 7);
}

// ---- work off the drawing thread (F-SDK-1085, KI-1721)

#[test]
fn a_package_read_runs_as_a_job_with_a_progress_line_and_nothing_else_acts_until_it_ends() {
    let mem = MemStore::demo();
    mem.hold_jobs(true);
    mem.set_progress("Reading store.example.test: 120 KB so far");
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    assert!(matches!(h.app.working(), Some(StoreJob::Review { .. })));
    let l = h.record();
    assert!(has_text(&l, "Reading the package… Reading store.example.test: 120 KB so far") && has_control(&l, "Cancel"), "{:?}", l.texts());
    assert!(matches!(h.app.view_state(), View::Detail(_)), "the details stay while the package is read");
    // other keys wait
    key(&mut h, 'r');
    assert!(!h.app.asking_to_remove());
    tick(&mut h);
    assert!(h.app.working().is_some());
    mem.hold_jobs(false);
    tick(&mut h);
    assert!(h.app.working().is_none() && matches!(h.app.view_state(), View::Review(..)), "{:?}", h.app.view_state());
}

#[test]
fn cancel_stops_a_read_changes_nothing_and_drops_its_answer() {
    let mem = MemStore::demo();
    mem.hold_jobs(true);
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    tap(&mut h, "Cancel");
    assert!(h.app.working().is_none() && h.app.message().is_some_and(|m| m.1 && m.0.contains("Nothing was changed")));
    assert_eq!(calls_with(&mem, "job_cancel").len(), 1);
    mem.hold_jobs(false);
    tick(&mut h);
    assert!(matches!(h.app.view_state(), View::Detail(_)), "the dropped answer does not open the review");
    // the port refuses to install what was not reviewed
    let mut port = mem.clone();
    assert!(port.install("tool", "folder-tidy").unwrap_err().contains("Review it first"));
    // Esc cancels too
    mem.hold_jobs(true);
    key(&mut h, 'i');
    press(&mut h, UiKey::Esc);
    assert!(h.app.working().is_none());
}

#[test]
fn an_update_being_applied_has_no_cancel_and_says_why_and_its_answer_arrives_on_the_heartbeat() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "PDF merge");
    key(&mut h, 'u');
    assert!(matches!(h.app.view_state(), View::Update(_)));
    mem.hold_jobs(true);
    key(&mut h, 'y');
    assert!(matches!(h.app.working(), Some(StoreJob::ApplyUpdate { .. })));
    let l = h.record();
    assert_eq!(centers(&l, "Cancel").len(), 1, "only the card's own Cancel: the job has none");
    assert!(has_text(&l, "cannot be stopped half-way"), "{:?}", l.texts());
    press(&mut h, UiKey::Esc);
    assert!(h.app.working().is_some(), "Esc does not cut a change off");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("cannot be stopped")));
    mem.hold_jobs(false);
    tick(&mut h);
    assert!(h.app.working().is_none() && h.app.message().is_some_and(|m| m.1 && m.0.contains("Updated PDF merge to 2.0.0")));
    assert!(matches!(h.app.view_state(), View::InstalledItem(_)));
}

#[test]
fn the_plan_of_an_update_and_check_for_news_and_update_all_run_as_jobs_too() {
    let mem = MemStore::demo();
    mem.hold_jobs(true);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Installed");
    tap(&mut h, "Check for news");
    assert!(matches!(h.app.working(), Some(StoreJob::Refresh)) && has_control(&h.record(), "Cancel"));
    mem.hold_jobs(false);
    tick(&mut h);
    assert!(h.app.message().is_some_and(|m| m.1), "{:?}", h.app.message());
    mem.hold_jobs(true);
    open_installed(&mut h, "PDF merge");
    key(&mut h, 'u');
    assert!(matches!(h.app.working(), Some(StoreJob::PlanUpdate { .. })) && matches!(h.app.view_state(), View::InstalledItem(_)));
    mem.hold_jobs(false);
    tick(&mut h);
    assert!(matches!(h.app.view_state(), View::Update(_)));
    key(&mut h, 'n');
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Update all");
    tap_last(&mut h, "Update all");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("updated")), "{:?}", h.app.message());
}

#[test]
fn a_second_job_is_refused_in_words_while_one_runs() {
    let mem = MemStore::demo();
    mem.hold_jobs(true);
    let mut port = mem.clone();
    port.job_start(StoreJob::Refresh).unwrap();
    assert!(port.job_start(StoreJob::Refresh).unwrap_err().contains("Wait for the current job"));
    let st = port.job_status().unwrap();
    assert!(st.can_cancel && st.label.contains("catalogs"));
    assert!(port.job_cancel().is_ok() && port.job_cancel().unwrap_err().contains("Nothing is running"));
}

// ---- the key check of a store added by address (KI-1722) and the rest of Settings (F-SDK-1562)

#[test]
fn a_store_added_by_address_is_read_first_and_added_only_after_its_fingerprint_is_confirmed_with_the_key_pinned() {
    let mem = MemStore::demo();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Add a catalog");
    type_text(&mut h, "Team");
    press(&mut h, UiKey::Enter);
    retype(&mut h, 8, "https://team.example.test/catalog.json");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open());
    assert_eq!(mem.settings_now().sources.len(), 2, "nothing is added by the form");
    assert!(calls_with(&mem, "add_catalog").is_empty());
    let p = h.app.probe_shown().cloned().unwrap_or_else(|| panic!("{:?}", h.app.view_state()));
    assert_eq!(p.fingerprint, "AB12 CD34 EF56 AB12 CD34 EF56 AB12 CD34");
    let l = h.record();
    assert!(has_text(&l, "AB12 CD34 EF56 AB12 CD34 EF56 AB12 CD34") && has_text(&l, "Compare the key's fingerprint") && has_text(&l, "Not vouched for by IYAKKI"), "{:?}", l.texts());
    tap(&mut h, "The fingerprints match: add this store");
    let s = mem.settings_now();
    assert_eq!(s.sources.len(), 3);
    assert!(s.sources[2].pinned && s.sources[2].name == "Team", "{:?}", s.sources[2]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("key pinned")));
    tap_far(&mut h, "Settings");
    assert!(has_text(&h.record(), "key checked"), "{:?}", h.record().texts());
}

#[test]
fn cancelling_the_key_check_adds_nothing_and_a_store_that_cannot_be_read_says_so() {
    let mem = MemStore::demo();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Add a catalog");
    press(&mut h, UiKey::Enter);
    retype(&mut h, 8, "https://team.example.test/catalog.json");
    press(&mut h, UiKey::Enter);
    assert!(h.app.probe_shown().is_some());
    press(&mut h, UiKey::Esc);
    assert!(mem.settings_now().sources.len() == 2 && h.app.message().is_some_and(|m| m.0.contains("not added")));
    // an address that does not answer, and one that is not an address
    tap_far(&mut h, "Add a catalog");
    press(&mut h, UiKey::Enter);
    retype(&mut h, 8, "https://gone.example.test/catalog.json");
    press(&mut h, UiKey::Enter);
    assert!(h.app.probe_shown().is_none() && h.app.message().is_some_and(|m| !m.1 && m.0.contains("Could not read the store's catalog")), "{:?}", h.app.message());
    tap_far(&mut h, "Add a catalog");
    press(&mut h, UiKey::Enter);
    retype(&mut h, 8, "ftp://nope");
    press(&mut h, UiKey::Enter);
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("starts with https://")));
    assert_eq!(mem.settings_now().sources.len(), 2);
}

#[test]
fn the_port_refuses_a_wrong_fingerprint_a_missing_check_and_a_plain_address_add_and_a_person_who_is_not_an_administrator() {
    let mem = MemStore::demo();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut port = mem.clone();
    assert!(port.pin_probe("x", "AB12").unwrap_err().contains("Read the store first"));
    assert!(port.add_catalog("x", "https://team.example.test/catalog.json", false).unwrap_err().contains("key fingerprint is compared"), "KI-1722: no unchecked address");
    port.job_start(StoreJob::Probe { address: "https://team.example.test/catalog.json".into() }).unwrap();
    assert!(matches!(port.job_poll(), Some(iyakki_ui_sdk::store::JobResult::Probe(Ok(_)))));
    assert!(port.pin_probe("x", "00 00").unwrap_err().contains("does not match"));
    assert_eq!(mem.settings_now().sources.len(), 2);
    mem.set_admin(false);
    assert!(port.pin_probe("x", "AB12 CD34 EF56 AB12 CD34 EF56 AB12 CD34").unwrap_err().contains("administrators"));
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    assert!(!has_control(&h.record(), "Add a catalog") && !has_control(&h.record(), "Find USB sticks"));
}

#[test]
fn the_official_store_is_coming_soon_until_its_address_is_published_and_then_goes_through_the_same_key_check() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    assert!(!has_control(&h.record(), "Add the official IYAKKI store") && has_text(&h.record(), "oming soon"), "{:?}", h.record().texts());
    mem.set_official("https://official.example.test/catalog.json");
    mem.set_probe("https://official.example.test/catalog.json", probe("IYAKKI store", "https://official.example.test/catalog.json"));
    tap(&mut h, "Installed");
    tap(&mut h, "Settings");
    tap_far(&mut h, "Add the official IYAKKI store");
    assert!(h.app.probe_shown().is_some_and(|p| p.name == "IYAKKI store"));
    key(&mut h, 'y');
    assert!(mem.settings_now().sources.iter().any(|s| s.name == "IYAKKI store" && s.pinned), "{:?} {:?} {:?}", h.app.message(), h.app.view_state(), mem.settings_now().sources);
}

#[test]
fn find_usb_sticks_adds_the_stores_found_and_says_when_there_are_none() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Find USB sticks");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("No store found")));
    mem.set_sticks(&["/mnt/usb/one", "/mnt/usb/two"]);
    tap_far(&mut h, "Find USB sticks");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("2 store(s)")), "{:?}", h.app.message());
    assert_eq!(mem.settings_now().sources.len(), 4);
}

#[test]
fn publishing_goes_only_to_a_private_catalog_whose_key_was_checked_and_the_private_store_asks_the_shell_for_its_pages() {
    let mem = MemStore::demo();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    assert!(!has_control(&h.record(), "Publish to Work store"), "a catalog without a checked key is not offered");
    let mut port = mem.clone();
    assert!(port.set_publish_target("main").unwrap_err().contains("whose key was checked"));
    port.job_start(StoreJob::Probe { address: "https://team.example.test/catalog.json".into() }).unwrap();
    port.job_poll();
    port.pin_probe("Team", "ab12cd34ef56ab12cd34ef56ab12cd34").unwrap();
    tap(&mut h, "Installed");
    tap(&mut h, "Settings");
    tap_far(&mut h, "Publish to Team");
    assert_eq!(mem.settings_now().publish_target, "src3");
    assert!(has_text(&h.record(), "publishing goes here"), "{:?}", h.record().texts());
    tap_far(&mut h, "Deploy a private store to k3s");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "platform:private-store".to_string())));
    tap_far(&mut h, "Repair, reset or remove the private store");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "platform:private-store:manage".to_string())));
}

#[test]
fn a_package_from_a_file_is_read_and_reviewed_first_and_installed_only_on_the_yes() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Install from a file");
    type_text(&mut h, "/mnt/usb/notes.txt");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open() && h.app.message().is_some_and(|m| !m.1 && m.0.contains("not a package file")), "a file that is not a package is refused in words: {:?}", h.app.message());
    tap_far(&mut h, "Install from a file");
    type_text(&mut h, "/mnt/usb/notes.iyp");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Review(..)), "{:?}", h.app.view_state());
    assert!(has_text(&h.record(), "Nobody vouches for a package from a file") && has_control(&h.record(), "Install anyway"), "{:?}", h.record().texts());
    assert!(calls_with(&mem, "install").is_empty(), "nothing is installed by reading it");
    key(&mut h, 'y');
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Installed notes")));
    assert_eq!(calls_with(&mem, "install skill:notes").len(), 1);
}

#[test]
fn a_licence_is_added_from_what_was_copied_or_from_the_one_a_sellers_page_left_waiting() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    assert!(!has_control(&h.record(), "Add the licence that is waiting"));
    tap_far(&mut h, "Add a licence");
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open() && has_text(&h.record(), "The clipboard has no text"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    mem.set_clipboard(Some("LICENCE night-sky"));
    tap_far(&mut h, "Add a licence");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open() && h.app.message().is_some_and(|m| m.1 && m.0.contains("Licence added for Night sky")), "{:?}", h.app.message());
    mem.set_items(vec![CatalogItem { standing: Standing::Locked, price: "$4 once".into(), free: false, ..CatalogItem::plain("theme", "night-sky", "Night sky") }]);
    mem.set_licence_waiting(true);
    tap(&mut h, "Installed");
    tap(&mut h, "Settings");
    tap_far(&mut h, "Add the licence that is waiting");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Licence added")), "{:?}", h.app.message());
    assert!(!has_control(&h.record(), "Add the licence that is waiting"));
}

// ---- the Drivers chip (F-SDK-1563)

#[test]
fn the_drivers_chip_lists_the_drivers_for_this_machine_and_each_installs_the_way_its_row_says() {
    let mem = MemStore::demo().with_drivers();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    pick_drivers(&mut h);
    assert_eq!(h.app.type_filter(), Some("Drivers"));
    let l = h.record();
    assert!(has_text(&l, "Drivers for Example Computer Model 1"), "{:?}", l.texts());
    for t in ["Wi-Fi card", "Sound chip", "FaceTime camera", "Touch pad", "Firmware note"] {
        assert!(has_control(&l, t), "{t}: {:?}", names(&l));
    }
    assert!(!has_control(&l, "Update all") && !has_control(&l, "View: Flat"), "the chips of the installed list are not here");
    // from the catalog: through the review
    tap(&mut h, "Wi-Fi card");
    assert!(matches!(h.app.view_state(), View::Driver(_)));
    tap(&mut h, "Install");
    assert!(matches!(h.app.view_state(), View::Review(..)), "{:?}", h.app.view_state());
    key(&mut h, 'y');
    assert!(h.app.drivers_info().rows.iter().any(|r| r.id == "wifi-pack" && r.installed));
    assert_eq!(calls_with(&mem, "review extension:wifi-pack").len(), 1, "the review came first");
}

#[test]
fn a_driver_from_a_folder_or_the_manufacturers_file_is_made_into_a_package_and_reviewed_and_the_licence_must_be_accepted() {
    let mem = MemStore::demo().with_drivers();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    pick_drivers(&mut h);
    tap(&mut h, "Sound chip");
    assert!(has_control(&h.record(), "Install from a folder"));
    tap(&mut h, "Install from a folder");
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "/mnt/usb/firmware");
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Review(..)), "{:?} {:?}", h.app.view_state(), h.app.message());
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "FaceTime camera");
    tap(&mut h, "Install from Apple's file");
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "/mnt/usb/AppleCameraInterface");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("licence was not accepted")), "{:?}", h.app.message());
    assert!(!matches!(h.app.view_state(), View::Review(..)));
    tap(&mut h, "Install from Apple's file");
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "/mnt/usb/AppleCameraInterface");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Review(..)), "{:?} {:?}", h.app.view_state(), h.app.message());
}

#[test]
fn an_information_only_driver_has_nothing_to_install_and_an_installed_one_is_removed_after_a_question() {
    let mem = MemStore::demo().with_drivers();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    pick_drivers(&mut h);
    tap(&mut h, "Firmware note");
    assert!(!has_control(&h.record(), "Install") && !has_control(&h.record(), "Remove"), "{:?}", names(&h.record()));
    key(&mut h, 'i');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("information only")));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Touch pad");
    assert!(has_control(&h.record(), "Remove"));
    tap(&mut h, "Remove");
    assert!(h.app.asking_to_remove());
    assert!(calls_with(&mem, "remove_driver").is_empty(), "asked first");
    tap_last(&mut h, "Remove");
    assert!(h.app.drivers_info().rows.iter().any(|r| r.id == "touch-pack" && !r.installed));
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Removed Touch pad")));
    assert_eq!(h.app.drivers_info().rows.iter().filter(|r| r.from == DriverFrom::Info).count(), 1);
}

// ---- the chat tools

#[test]
fn the_chat_tools_are_named_apart_from_the_cores_and_everything_that_changes_something_asks() {
    let specs = tool_specs();
    assert!(specs.len() >= 20);
    let mut names: Vec<&str> = specs.iter().map(|t| t.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), specs.len(), "no name twice");
    assert!(specs.iter().all(|t| t.name.starts_with("storeapp_") && !t.description.is_empty() && t.schema.starts_with('{')));
    for free in ["storeapp_state", "storeapp_org", "storeapp_publishers", "storeapp_drivers", "storeapp_job_cancel", "storeapp_filter", "storeapp_review_cancel", "storeapp_open", "storeapp_snapshots"] {
        assert!(specs.iter().any(|t| t.name == free && !t.ask), "{free} is a free read");
    }
    for asking in ["storeapp_title", "storeapp_tags", "storeapp_group", "storeapp_move", "storeapp_view", "storeapp_rate", "storeapp_probe", "storeapp_probe_confirm", "storeapp_sticks", "storeapp_publish_target", "storeapp_install_file", "storeapp_review_confirm", "storeapp_driver_install", "storeapp_driver_remove", "storeapp_licence", "storeapp_buy", "storeapp_restore"] {
        assert!(specs.iter().any(|t| t.name == asking && t.ask), "{asking} asks");
    }
}

#[test]
fn the_chat_tools_do_what_the_buttons_do_through_the_same_port() {
    let mem = MemStore::demo().with_drivers();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    mem.set_buy("night-sky", "https://seller.example.test/pay");
    mem.set_open("meeting-notes", "notes", "n");
    let mut app = StoreApp::new(Box::new(mem.clone()));
    assert!(app.run_tool("storeapp_title", r#"{"id":"tool:folder-tidy","title":"Sorter"}"#).unwrap().contains("Sorter"));
    assert!(app.run_tool("storeapp_tags", r#"{"id":"tool:folder-tidy","tags":"a, b"}"#).unwrap().contains("2 tags"));
    assert!(app.run_tool("storeapp_group", r#"{"action":"make","name":"Work"}"#).unwrap().contains("made"));
    assert!(app.run_tool("storeapp_move", r#"{"id":"tool:folder-tidy","group":"g1"}"#).unwrap().contains("Moved to"));
    assert!(app.run_tool("storeapp_group", r#"{"action":"fold","group":"g1"}"#).unwrap().contains("folded"));
    assert!(app.run_tool("storeapp_group", r#"{"action":"bogus"}"#).is_err());
    let org = app.run_tool("storeapp_org", "{}").unwrap();
    assert!(org.contains("Group g1: Work") && org.contains("tool:folder-tidy is called Sorter") && org.contains("a, b") && org.contains("in group g1"), "{org}");
    assert!(app.run_tool("storeapp_view", r#"{"view":"groups"}"#).is_ok() && app.run_tool("storeapp_view", r#"{"view":"nonsense"}"#).is_err());
    assert!(app.run_tool("storeapp_rate", r#"{"id":"tool:folder-tidy","stars":5,"comment":"fine"}"#).is_ok());
    assert!(app.run_tool("storeapp_publishers", "{}").unwrap().contains("Acme Labs: Verified, 2 app(s)"));
    let d = app.run_tool("storeapp_drivers", "{}").unwrap();
    assert!(d.contains("wifi-pack: Wi-Fi card") && d.contains("information only"), "{d}");
    assert!(app.run_tool("storeapp_driver_install", r#"{"id":"bios-note"}"#).unwrap_err().contains("information only"));
    assert!(app.run_tool("storeapp_driver_remove", r#"{"id":"touch-pack"}"#).unwrap().contains("Removed Touch pad"));
    assert!(app.run_tool("storeapp_buy", r#"{"id":"theme:night-sky"}"#).is_ok());
    assert_eq!(app.take_request(), Some(("browser".into(), "https://seller.example.test/pay".into())));
    assert!(app.run_tool("storeapp_open", r#"{"id":"skill:meeting-notes"}"#).is_ok());
    assert_eq!(app.take_request(), Some(("notes".into(), "n".into())));
    assert!(app.run_tool("storeapp_open", r#"{"id":"tool:pdf-merge"}"#).unwrap_err().contains("nowhere to open"));
    assert!(app.run_tool("storeapp_nothing", "{}").is_err());
    assert!(app.run_tool("storeapp_title", "not json").is_err());
}

#[test]
fn the_chat_tools_add_a_store_only_after_its_fingerprint_is_on_the_screen_and_install_a_package_only_after_its_review() {
    let mem = MemStore::demo();
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut app = StoreApp::new(Box::new(mem.clone()));
    assert!(app.run_tool("storeapp_probe_confirm", "{}").unwrap_err().contains("No key check is on the screen"));
    let out = app.run_tool("storeapp_probe", r#"{"address":"https://team.example.test/catalog.json","name":"Team"}"#).unwrap();
    assert!(out.contains("AB12 CD34") && out.contains("waiting for the person to compare"), "{out}");
    assert_eq!(mem.settings_now().sources.len(), 2, "reading the store adds nothing");
    assert!(app.run_tool("storeapp_probe_confirm", "{}").unwrap().contains("key pinned"));
    assert!(mem.settings_now().sources.iter().any(|s| s.name == "Team" && s.pinned));
    assert!(app.run_tool("storeapp_review_confirm", "{}").unwrap_err().contains("No review is on the screen"));
    assert!(app.run_tool("storeapp_install_file", r#"{"path":"/mnt/usb/x.txt"}"#).unwrap_err().contains("not a package file"));
    let out = app.run_tool("storeapp_install_file", r#"{"path":"/mnt/usb/x.iyp"}"#).unwrap();
    assert!(out.contains("install review of x"), "{out}");
    assert!(calls_with(&mem, "install skill:x").is_empty());
    assert!(app.run_tool("storeapp_review_confirm", "{}").unwrap().contains("Installed x"));
    assert!(app.run_tool("storeapp_review_cancel", "{}").is_ok());
    mem.hold_jobs(true);
    assert!(app.run_tool("storeapp_probe", r#"{"address":"https://team.example.test/catalog.json"}"#).unwrap().contains("Reading the store's key"));
    assert!(app.run_tool("storeapp_state", "{}").unwrap().contains("Working: Reading the store's key"));
    assert!(app.run_tool("storeapp_job_cancel", "{}").unwrap().contains("Cancelled"));
    assert!(app.run_tool("storeapp_licence", r#"{"source":"waiting"}"#).unwrap_err().contains("No licence is waiting"));
    mem.set_admin(false);
    assert!(app.run_tool("storeapp_sticks", "{}").is_err() && app.run_tool("storeapp_publish_target", r#"{"id":"main"}"#).is_err());
}

#[test]
fn the_chat_filter_tool_narrows_the_lists_like_the_chips() {
    let mem = MemStore::demo();
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.show_section(Section::Installed);
    assert!(app.run_tool("storeapp_filter", r#"{"what":"updates","on":true}"#).is_ok());
    assert_eq!(app.installed_shown(), ["PDF merge"]);
    assert!(app.run_tool("storeapp_filter", r#"{"what":"updates","on":false}"#).is_ok());
    assert!(app.run_tool("storeapp_filter", r#"{"what":"type","value":"Skills"}"#).is_ok());
    assert_eq!(app.installed_shown(), ["Meeting notes"]);
    assert!(app.run_tool("storeapp_filter", r#"{"what":"type","value":"Nonsense"}"#).is_err());
    assert!(app.run_tool("storeapp_filter", r#"{"what":"publisher","value":"Acme Labs"}"#).is_ok());
    assert!(app.run_tool("storeapp_filter", r#"{"what":"bogus"}"#).is_err());
}

// ---- the copies of an item's data (F-SDK-1563)

fn with_copies() -> MemStore {
    let mem = MemStore::demo();
    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
    mem.set_snapshot("meeting-notes", "pre-update-1.0.0-100", 100, 3, 2048);
    mem.set_snapshot("meeting-notes", "pre-update-1.1.0-200", 200, 5, 4096);
    mem
}

#[test]
fn an_item_that_has_data_copies_lists_them_and_offers_restore_and_one_without_has_neither() {
    let mem = with_copies();
    let mut h = host(&mem, 1280, 1000);
    open_installed(&mut h, "Meeting notes");
    let l = h.record();
    assert!(has_text(&l, "COPIES OF ITS DATA") && has_text(&l, "pre-update-1.1.0-200") && has_text(&l, "pre-update-1.0.0-100"), "{:?}", l.texts());
    assert!(has_control(&l, "Restore data"), "{:?}", names(&l));
    // an item with no copy shows no heading and no button
    let none = MemStore::demo();
    let mut h2 = host(&none, 1280, 1000);
    open_installed(&mut h2, "Meeting notes");
    let l2 = h2.record();
    assert!(!has_text(&l2, "COPIES OF ITS DATA") && !has_control(&l2, "Restore data"));
    key(&mut h2, 'd');
    assert!(h2.app.message().is_some_and(|m| !m.1 && m.0.contains("no copy of its data")), "{:?}", h2.app.message());
    assert!(calls_with(&none, "restore_data").is_empty());
}

#[test]
fn restoring_data_picks_a_copy_then_asks_by_name_and_only_the_yes_puts_it_back() {
    let mem = with_copies();
    let mut h = host(&mem, 1280, 1000);
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Restore data");
    assert!(h.app.form_open());
    // the second copy of the list (the older one)
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(!h.app.form_open() && has_text(&l, "pre-update-1.0.0-100") && has_text(&l, "never deleted"), "{:?}", l.texts());
    assert!(calls_with(&mem, "restore_data").is_empty(), "nothing before the yes");
    // no: nothing happens
    key(&mut h, 'n');
    assert!(calls_with(&mem, "restore_data").is_empty());
    // again, and yes
    tap(&mut h, "Restore data");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    tap_last(&mut h, "Put it back");
    assert_eq!(calls_with(&mem, "restore_data"), ["restore_data skill:meeting-notes pre-update-1.0.0-100"]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("is back as it was in pre-update-1.0.0-100") && m.0.contains(".rolled-back-")), "{:?}", h.app.message());
}

#[test]
fn the_port_refuses_a_copy_that_is_not_there_and_an_item_that_is_not_installed_in_words() {
    let mem = with_copies();
    let mut port = mem.clone();
    assert!(port.restore_data("skill:meeting-notes", "nope").unwrap_err().contains("no data copy named nope"));
    assert!(port.restore_data("tool:folder-tidy", "pre-update-1.1.0-200").unwrap_err().contains("not installed"));
    assert!(port.data_snapshots("tool:folder-tidy").unwrap_err().contains("not installed"));
    let got = port.data_snapshots("skill:meeting-notes").unwrap();
    assert_eq!(got.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["pre-update-1.1.0-200", "pre-update-1.0.0-100"], "newest first");
}

#[test]
fn the_chat_tools_list_the_copies_free_and_put_data_back_only_through_the_asking_tool() {
    let mem = with_copies();
    let mut app = StoreApp::new(Box::new(mem.clone()));
    let specs = tool_specs();
    assert!(specs.iter().any(|t| t.name == "storeapp_snapshots" && !t.ask) && specs.iter().any(|t| t.name == "storeapp_restore" && t.ask));
    let l = app.run_tool("storeapp_snapshots", r#"{"id":"skill:meeting-notes"}"#).unwrap();
    assert!(l.lines().next().unwrap().starts_with("pre-update-1.1.0-200") && l.contains("pre-update-1.0.0-100"), "{l}");
    assert!(app.run_tool("storeapp_snapshots", r#"{"id":"skill:example"}"#).unwrap().contains("No copy"));
    assert!(app.run_tool("storeapp_restore", r#"{"id":"skill:meeting-notes","snapshot":"nope"}"#).unwrap_err().contains("no data copy"));
    assert!(app.run_tool("storeapp_restore", r#"{"id":"skill:meeting-notes","snapshot":"pre-update-1.1.0-200"}"#).unwrap().contains("is back as it was"));
    assert_eq!(calls_with(&mem, "restore_data").len(), 2);
}

#[test]
fn a_groups_colour_has_a_word_in_the_manager_in_the_answer_and_in_the_chat_tool() {
    let mem = MemStore::demo();
    let mut port = mem.clone();
    port.create_group("Work").unwrap();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Installed");
    tap(&mut h, "View: Flat");
    tap(&mut h, "Manage groups");
    let l = h.record();
    let first = h.app.org().groups[0].colour;
    assert!(has_text(&l, &format!("Work ({})", super::super::org::colour_name(first))), "{:?}", l.texts());
    tap(&mut h, "Colour of Work");
    let now = super::super::org::colour_name(h.app.org().groups[0].colour);
    assert_ne!(now, super::super::org::colour_name(first));
    assert!(h.app.message().is_some_and(|m| m.1 && m.0 == format!("Work is now {now}.")), "{:?}", h.app.message());
    assert!(has_text(&h.record(), &format!("Work ({now})")));
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.show_section(Section::Installed);
    assert!(app.run_tool("storeapp_org", "{}").unwrap().contains(&format!("Work ({now})")));
    let all: std::collections::BTreeSet<String> = (0..8u8).map(super::super::org::colour_name).collect();
    assert_eq!(all.len(), 8, "eight colours, eight words");
}

// ---- F-SDK-2481: an order inside a group, keys and drag

fn two_in_a_group(mem: &MemStore) -> StoreApp {
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.run_tool("storeapp_group", r#"{"action":"make","name":"Work"}"#).unwrap();
    app.run_tool("storeapp_move", r#"{"id":"skill:meeting-notes","group":"g1"}"#).unwrap();
    app.run_tool("storeapp_move", r#"{"id":"tool:pdf-merge","group":"g1"}"#).unwrap();
    app.run_tool("storeapp_view", r#"{"view":"groups"}"#).unwrap();
    app
}

#[test]
fn the_keys_move_the_item_under_the_cursor_up_and_down_inside_its_group_and_the_order_is_kept() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Installed");
    let mut app = two_in_a_group(&mem);
    let _ = &mut app;
    h.app.load();
    let before = h.app.installed_shown();
    assert_eq!(before.len(), 2, "{before:?}");
    // the cursor starts on the heading of the group: one step down is the first item
    press(&mut h, UiKey::Down);
    key(&mut h, ']');
    let after = h.app.installed_shown();
    assert_eq!(after, vec![before[1].clone(), before[0].clone()], "{after:?}");
    assert!(h.app.message().is_some_and(|m| m.0 == "Moved down." && m.1), "{:?}", h.app.message());
    // the cursor followed the item: up puts it back
    key(&mut h, '[');
    assert_eq!(h.app.installed_shown(), before);
    // first stays first
    key(&mut h, '[');
    assert!(h.app.message().is_some_and(|m| m.0.contains("first already")));
    assert_eq!(h.app.installed_shown(), before);
    // a fresh app on the same port shows the saved order
    key(&mut h, ']');
    let mut again = StoreApp::new(Box::new(mem.clone()));
    again.load();
    assert_eq!(again.org().order.iter().find(|(g, _)| g == "g1").map(|(_, v)| v.len()), Some(2));
}

#[test]
fn the_keys_say_what_to_do_when_the_list_is_not_arranged_by_groups_or_the_cursor_is_on_a_heading() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Installed");
    key(&mut h, ']');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("by your groups first")), "{:?}", h.app.message());
    let _ = two_in_a_group(&mem);
    h.app.load();
    h.app.nudge_installed("head:g1", 1);
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("not a heading")), "{:?}", h.app.message());
}

#[test]
fn dragging_an_item_onto_a_group_heading_or_onto_another_item_moves_it_there_and_the_list_follows() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Installed");
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.run_tool("storeapp_group", r#"{"action":"make","name":"Work"}"#).unwrap();
    app.run_tool("storeapp_view", r#"{"view":"groups"}"#).unwrap();
    h.app.load();
    assert_eq!(h.app.installed_headings(), vec!["Work".to_string(), "Ungrouped".to_string()]);
    // a real mouse drag of Meeting notes onto the heading of Work
    let l = h.record();
    let (x0, y0) = center_of(&l, "Meeting notes");
    let (x1, y1) = center_of(&l, "Work");
    h.mouse(x0, y0, Phase::Down, 0);
    h.mouse((x0 + x1) / 2.0, (y0 + y1) / 2.0, Phase::Move, 20);
    h.mouse(x1, y1, Phase::Move, 40);
    h.mouse(x1, y1, Phase::Up, 60);
    assert_eq!(h.app.org().assign, vec![("skill:meeting-notes".to_string(), "g1".to_string())], "{:?}", h.app.message());
    // drag PDF merge onto Meeting notes: it joins that group, just before it
    let l = h.record();
    let (x0, y0) = center_of(&l, "PDF merge");
    let (x1, y1) = center_of(&l, "Meeting notes");
    h.mouse(x0, y0, Phase::Down, 100);
    h.mouse((x0 + x1) / 2.0, (y0 + y1) / 2.0, Phase::Move, 120);
    h.mouse(x1, y1, Phase::Move, 140);
    h.mouse(x1, y1, Phase::Up, 160);
    let o = h.app.org().clone();
    assert!(o.group_of("tool:pdf-merge").is_some_and(|g| g.id == "g1"), "{o:?}");
    assert_eq!(h.app.installed_shown(), vec!["PDF merge".to_string(), "Meeting notes".to_string()]);
    // onto Ungrouped takes it out again
    h.app.drop_installed("skill:meeting-notes", "head:-");
    assert!(h.app.org().group_of("skill:meeting-notes").is_none(), "{:?}", h.app.message());
    // the same drag with the list not arranged by groups says why
    app.run_tool("storeapp_view", r#"{"view":"flat"}"#).unwrap();
    h.app.load();
    h.app.drop_installed("skill:meeting-notes", "tool:pdf-merge");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("by your groups first")));
}

#[test]
fn the_chat_orders_items_through_the_asking_tool_and_the_org_reading_lists_the_order() {
    let specs = tool_specs();
    assert!(specs.iter().find(|s| s.name == "storeapp_order").unwrap().ask);
    let mem = MemStore::demo();
    let mut app = two_in_a_group(&mem);
    app.show_section(Section::Installed);
    assert!(app.run_tool("storeapp_order", r#"{"id":"skill:nope","action":"up"}"#).unwrap_err().contains("not installed"));
    assert!(app.run_tool("storeapp_order", r#"{"id":"tool:pdf-merge","action":"sideways"}"#).is_err());
    assert!(app.run_tool("storeapp_order", r#"{"id":"tool:pdf-merge","action":"up"}"#).is_ok());
    assert!(app.run_tool("storeapp_order", r#"{"id":"skill:meeting-notes","action":"place","group":"g1","before":"tool:pdf-merge"}"#).is_ok());
    let org = app.run_tool("storeapp_org", "{}").unwrap();
    assert!(org.contains("Order in g1: skill:meeting-notes, tool:pdf-merge"), "{org}");
    assert!(app.run_tool("storeapp_order", r#"{"id":"skill:meeting-notes","action":"place","group":"g9"}"#).unwrap_err().contains("no such group"));
    app.run_tool("storeapp_view", r#"{"view":"flat"}"#).unwrap();
    assert!(app.run_tool("storeapp_order", r#"{"id":"tool:pdf-merge","action":"down"}"#).unwrap_err().contains("by your groups first"));
}

// ---- a finger drag of an installed row, and the drop mark (F-SDK-7442)

use iyakki_ui_sdk::event::Phase as P;

/// The groups view (a tile grid) with Work holding Meeting notes; the page is small, so the list has to scroll.
fn small_groups_page(mem: &MemStore, w: u32, hgt: u32) -> Host<StoreApp> {
    // the two real items first, then twenty fillers: the list is longer than the pane
    let mut items = vec![
        CatalogItem { standing: Standing::Installed, ..CatalogItem::plain("skill", "meeting-notes", "Meeting notes") },
        CatalogItem { standing: Standing::Installed, ..CatalogItem::plain("tool", "pdf-merge", "PDF merge") },
    ];
    items.extend((0..20).map(|i| CatalogItem { standing: Standing::Installed, ..CatalogItem::plain("tool", &format!("zulu-{i:02}"), &format!("Zulu {i:02}")) }));
    mem.set_items(items);
    let mut h = host(mem, w, hgt);
    tap(&mut h, "Installed");
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.run_tool("storeapp_group", r#"{"action":"make","name":"Work"}"#).unwrap();
    app.run_tool("storeapp_move", r#"{"id":"skill:meeting-notes","group":"g1"}"#).unwrap();
    app.run_tool("storeapp_view", r#"{"view":"groups"}"#).unwrap();
    h.app.load();
    h
}

fn marks(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Line(..))).count()
}

#[test]
fn a_long_press_then_a_finger_carries_an_installed_row_a_mark_shows_where_it_lands_and_lifting_puts_it_there() {
    let mem = MemStore::demo();
    let mut h = small_groups_page(&mem, 800, 760);
    assert!(h.app.inst_list.reorder, "the groups arrangement can be reordered by a finger");
    let n = h.app.inst_list.rows().len();
    assert!(h.app.inst_list.rows_that_fit() < n, "the list is long enough to scroll: {} rows, {} shown", n, h.app.inst_list.rows_that_fit());
    let l = h.record();
    assert_eq!(marks(&l), 0);
    let (x0, y0) = center_of(&l, "PDF merge");
    let (x1, y1) = center_of(&l, "Meeting notes");
    // press and hold: the row is picked up, nothing scrolled, nothing changed yet
    h.finger(x0, y0, P::Down, 0);
    h.tick(600);
    assert_eq!(h.app.inst_list.carrying(), Some("tool:pdf-merge"));
    let scrolled = h.app.inst_list.first_row();
    // the finger goes over Meeting notes: the mark is drawn there
    h.finger((x0 + x1) / 2.0, (y0 + y1) / 2.0, P::Move, 650);
    h.finger(x1, y1, P::Move, 700);
    assert_eq!(h.app.inst_list.drop_target().as_deref(), Some("skill:meeting-notes"));
    assert_eq!(marks(&h.record()), 1, "one line marks where the row will land");
    assert!(h.app.org().group_of("tool:pdf-merge").is_none(), "nothing moved before the finger lifts");
    // lift: it joins Work, just before Meeting notes, and the mark is gone
    h.finger(x1, y1, P::Up, 750);
    let o = h.app.org().clone();
    assert!(o.group_of("tool:pdf-merge").is_some_and(|g| g.id == "g1"), "{o:?} {:?}", h.app.message());
    assert_eq!(h.app.installed_shown().iter().take(2).cloned().collect::<Vec<_>>(), vec!["PDF merge".to_string(), "Meeting notes".to_string()]);
    assert!(h.app.inst_list.carrying().is_none());
    assert_eq!(marks(&h.record()), 0);
    assert_eq!(h.app.inst_list.first_row(), scrolled.min(h.app.inst_list.first_row()), "the list did not scroll while the row was carried over visible rows");
}

#[test]
fn a_finger_dropped_on_a_heading_puts_the_row_last_in_that_group_and_escape_puts_a_carried_row_down_without_a_change() {
    let mem = MemStore::demo();
    let mut h = small_groups_page(&mem, 800, 760);
    let l = h.record();
    let (x0, y0) = center_of(&l, "PDF merge");
    let (xh, yh) = center_of(&l, "Work");
    h.finger(x0, y0, P::Down, 0);
    h.tick(600);
    h.finger(xh, yh, P::Move, 650);
    assert_eq!(h.app.inst_list.drop_target().as_deref(), Some("head:g1"));
    // a heading is outlined, not underlined
    let d = h.record();
    assert_eq!(marks(&d), 0);
    assert!(d.ops.iter().any(|o| matches!(o, Op::Outline(..))));
    // Esc puts the row down: nothing changed, and the lift afterwards drops nothing
    press(&mut h, UiKey::Esc);
    assert!(h.app.inst_list.carrying().is_none());
    h.finger(xh, yh, P::Up, 700);
    assert!(h.app.org().group_of("tool:pdf-merge").is_none());
    // the same carry, lifted over the heading: it goes last in Work
    h.finger(x0, y0, P::Down, 1000);
    h.tick(1600);
    h.finger(xh, yh, P::Move, 1650);
    h.finger(xh, yh, P::Up, 1700);
    assert!(h.app.org().group_of("tool:pdf-merge").is_some_and(|g| g.id == "g1"), "{:?}", h.app.message());
}

#[test]
fn a_quick_finger_drag_still_scrolls_the_installed_list_and_changes_no_group_and_a_flat_list_picks_nothing_up() {
    let mem = MemStore::demo();
    let mut h = small_groups_page(&mem, 800, 760);
    let l = h.record();
    let (x0, y0) = center_of(&l, "PDF merge");
    let before = h.app.org().clone();
    h.finger(x0, y0, P::Down, 0);
    h.finger(x0, y0 - 40.0, P::Move, 30);
    h.finger(x0, y0 - 120.0, P::Move, 60);
    h.finger(x0, y0 - 120.0, P::Up, 90);
    assert!(h.app.inst_list.carrying().is_none());
    assert_eq!(h.app.org().assign, before.assign, "a quick drag changes no group");
    assert!(h.app.inst_list.first_row() > 0, "the quick drag scrolled the list");
    // a flat list (not arranged by groups) is not reorderable: a long press picks nothing up
    let mut app = StoreApp::new(Box::new(mem.clone()));
    app.run_tool("storeapp_view", r#"{"view":"flat"}"#).unwrap();
    h.app.load();
    assert!(!h.app.inst_list.reorder);
    let l = h.record();
    let (x, y) = center_of(&l, "Zulu 00");
    h.finger(x, y, P::Down, 1000);
    h.tick(1600);
    assert!(h.app.inst_list.carrying().is_none());
    h.finger(x, y, P::Up, 1700);
}

// ---- Q-UX1 (owner 2026-12-03): the Settings notes, the head titles, the button labels and the colours

/// The notes that say what is not available yet sit under one heading at the bottom of Settings and are not buttons.
#[test]
fn the_not_available_yet_notes_sit_under_one_heading_at_the_bottom_and_are_not_buttons() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    let l = h.record();
    let texts = l.texts();
    let at = texts.iter().position(|t| *t == "Not available yet").unwrap_or_else(|| panic!("{texts:?}"));
    let note = texts.iter().position(|t| t.contains("oming soon")).unwrap_or_else(|| panic!("{texts:?}"));
    assert!(note > at, "the note must come under its heading: {texts:?}");
    let headings = ["Catalogs", "Private store", "Discover", "Updates", "Licences and keys"];
    assert!(texts[at + 1..].iter().all(|t| !headings.contains(t)), "the heading is the last one: {texts:?}");
    assert!(!has_control(&l, "Add the official IYAKKI store"), "no button for a store that is not there yet");
}

/// The private store button has the name the private store sentence points to.
#[test]
fn the_private_store_button_has_the_name_the_sentence_points_to() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 1000);
    tap(&mut h, "Settings");
    assert!(has_control(&h.record(), "Deploy a private store to k3s"), "{:?}", names(&h.record()));
}

/// A title in the head (the probe's "Add the store ..." line) wraps to a second line on a phone instead of ending in an ellipsis.
#[test]
fn a_long_title_in_the_head_wraps_and_is_never_cut_on_a_phone() {
    let mem = MemStore::demo();
    let name = "Team store for the whole office and the field crews";
    mem.set_probe("https://team.example.test/catalog.json", probe(name, "https://team.example.test/catalog.json"));
    let mut h = host(&mem, 360, 740);
    tap_far(&mut h, "Settings");
    tap_far(&mut h, "Add a catalog");
    type_text(&mut h, name);
    press(&mut h, UiKey::Enter);
    retype(&mut h, 8, "https://team.example.test/catalog.json");
    press(&mut h, UiKey::Enter);
    assert!(h.app.probe_shown().is_some(), "{:?}", h.app.view_state());
    let texts = h.record().texts().iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert!(!texts.iter().any(|t| t.starts_with("Add the store") && t.contains('\u{2026}')), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("crews") && t.ends_with('?')), "the whole title: its last line ends with the question mark: {texts:?}");
}

/// The action buttons use the one neutral text colour in every skin, the same as body titles; the accent stays for the one primary action.
#[test]
fn the_action_buttons_use_the_neutral_text_colour_in_every_skin() {
    use iyakki_ui_sdk::skins::shipped;
    for (key, res) in shipped() {
        let Ok(s) = res else { continue };
        let mem = MemStore::demo();
        let mut h = host_look(&mem, s.look, 800, 3000);
        tap(&mut h, "Settings");
        let l = h.record();
        let colour = |t: &str| {
            l.ops.iter().find_map(|o| match o {
                Op::Text { text, color, .. } | Op::TextEx { text, color, .. } if text == t => Some(*color),
                _ => None,
            })
        };
        let body = colour("Show the catalog").unwrap_or_else(|| panic!("{key}: no body title"));
        for label in ["Add a catalog", "Find USB sticks", "Install from a file"] {
            assert_eq!(colour(label), Some(body), "{key}: the action {label} must use the one neutral colour");
        }
    }
}

#[test]
fn a_store_behind_a_private_certificate_shows_the_certificate_as_a_second_line_and_a_public_one_shows_none() {
    let mem = MemStore::demo();
    let mut lan = probe("LAN store", "https://store.lan:8443/catalog.json");
    lan.tls = "Certificate: no public authority signs it. For CN=store.lan, valid until 2027-03-01. SHA-256 ABCD EF01".into();
    mem.set_probe("https://store.lan:8443/catalog.json", lan);
    mem.set_probe("https://team.example.test/catalog.json", probe("Team store", "https://team.example.test/catalog.json"));
    let mut h = host(&mem, 1280, 1000);
    for (address, shows) in [("https://store.lan:8443/catalog.json", true), ("https://team.example.test/catalog.json", false)] {
        tap(&mut h, "Settings");
        tap_far(&mut h, "Add a catalog");
        press(&mut h, UiKey::Enter);
        retype(&mut h, 8, address);
        press(&mut h, UiKey::Enter);
        let l = h.record();
        assert_eq!(has_text(&l, "THE SERVER'S CERTIFICATE") && has_text(&l, "no public authority signs it"), shows, "{address}: {:?}", l.texts());
        assert!(has_text(&l, "THE KEY'S FINGERPRINT"), "the key line is always there");
        press(&mut h, UiKey::Esc);
        tap(&mut h, "Installed");
    }
}
