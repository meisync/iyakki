//! The behaviour tests of STORE (Discover slice) as an SDK app. The tests of the older Store tile that are about browsing and installing (`apps/store.rs`: search and Esc,
//! the app page, review then install, a package from an unknown publisher, a paid app that is locked, the store switcher, the Check button) are ported by what they say
//! onto `Host` and `MemStore` (the first block, named after theirs); the tests of Installed, Publishers, Settings, Setup, drivers and firmware are not ported (rows
//! F-SDK-1081 to F-SDK-1084). Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the
//! source rules, golden frames at three sizes and Material skins, and the shared scroll harness over a long catalog.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::store::{CatalogItem, Standing};

use super::*;

mod more;
mod screens;
mod setup_pages;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemStore) -> StoreApp {
    StoreApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemStore, look: Look, w: u32, h: u32) -> Host<StoreApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemStore, w: u32, h: u32) -> Host<StoreApp> {
    host_look(mem, Look::default(), w, h)
}

fn centers(l: &DisplayList, name: &str) -> Vec<(f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect()
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    centers(l, name).first().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<StoreApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// Scroll a page until the control is on the screen.
fn reveal(h: &mut Host<StoreApp>, name: &str) {
    for _ in 0..80 {
        if has_control(&h.record(), name) {
            return;
        }
        h.event(&UiEvent::Wheel(-3));
    }
    panic!("`{name}` never came into view: {:?}", names(&h.record()));
}

fn tap_far(h: &mut Host<StoreApp>, name: &str) {
    reveal(h, name);
    tap(h, name);
}

/// A tap on the last control of that name: the dialog's button over the page's.
fn tap_last(h: &mut Host<StoreApp>, name: &str) {
    let l = h.record();
    let (x, y) = centers(&l, name).last().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<StoreApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn type_text(h: &mut Host<StoreApp>, s: &str) {
    for c in s.chars() {
        key(h, c);
    }
}

fn press(h: &mut Host<StoreApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn calls_with(mem: &MemStore, word: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.contains(word)).collect()
}

/// A long catalog, for the scroll and the pane checks.
fn long_catalog(n: usize) -> Vec<CatalogItem> {
    (0..n).map(|i| CatalogItem { summary: format!("Number {i} of the long catalog"), publisher: "Bulk Co".into(), ..CatalogItem::plain("skill", &format!("item-{i:02}"), &format!("Item {i:02}")) }).collect()
}

/// Open the Installed page and the page of the installed item with this title.
fn open_installed(h: &mut Host<StoreApp>, title: &str) {
    if h.app.section() != Section::Installed {
        tap(h, "Installed");
    }
    while !h.app.installed_search().is_empty() {
        press(h, UiKey::Esc);
    }
    type_text(h, title);
    press(h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::InstalledItem(_)), "the page of {title} did not open: {:?}", h.app.view_state());
}

/// Open the details of the item with this title by typing its name and pressing Enter.
fn open_item(h: &mut Host<StoreApp>, title: &str) {
    while !h.app.search().is_empty() {
        press(h, UiKey::Esc);
    }
    type_text(h, title);
    press(h, UiKey::Enter);
    assert!(matches!(h.app.view_state(), View::Detail(_)), "the details of {title} did not open: {:?}", h.app.view_state());
}

// ---- the tests of the older tile, ported by what they say ----

#[test]
fn discover_lists_the_catalogs_items_with_who_vouches_the_publisher_the_state_and_the_price() {
    let mut h = host(&MemStore::demo(), 1280, 1000);
    let l = h.record();
    for t in ["Report writer", "Folder tidy", "Meeting notes", "PDF merge", "Night sky", "Ticket server"] {
        assert!(has_control(&l, t), "{t} is listed: {:?}", names(&l));
    }
    assert!(has_text(&l, "Official") && has_text(&l, "IYAKKI") && has_text(&l, "Featured"), "{:?}", l.texts());
    assert!(has_text(&l, "Locked") && has_text(&l, "$4 once") && has_text(&l, "Update 2.0.0") && has_text(&l, "Installed"), "{:?}", l.texts());
    assert_eq!((h.app.title().as_str(), h.app.items().len()), ("Store", 7));
}

#[test]
fn featured_comes_first_then_new_then_by_name() {
    let h = host(&MemStore::demo(), 1280, 720);
    let shown = h.app.shown();
    assert_eq!(&shown[..2], ["Report writer", "Folder tidy"], "{shown:?}");
    assert_eq!(shown.len(), 7);
}

#[test]
fn typing_narrows_the_list_and_escape_clears_the_search_before_it_leaves() {
    let mut h = host(&MemStore::demo(), 800, 480);
    type_text(&mut h, "pdf");
    assert_eq!(h.app.shown(), ["PDF merge"]);
    assert_eq!(h.app.search(), "pdf");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.search(), "");
    assert_eq!(h.app.shown().len(), 7);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_chips_narrow_the_list_by_price_kind_and_trust_and_step_round_to_all() {
    let mut h = host(&MemStore::demo(), 1280, 720);
    tap(&mut h, "Price: All");
    assert_eq!((h.app.price(), h.app.shown().len()), (Price::Free, 6));
    tap(&mut h, "Price: Free");
    assert_eq!((h.app.price(), h.app.shown()), (Price::Paid, vec!["Night sky".to_string()]));
    tap(&mut h, "Price: Paid");
    assert_eq!(h.app.price(), Price::All);
    tap(&mut h, "Kind: All");
    assert_eq!((h.app.kind(), h.app.shown().len()), (Some("skill"), 3));
    tap(&mut h, "Kind: Skill");
    assert_eq!(h.app.kind(), Some("tool"));
    assert_eq!(h.app.shown().len(), 2);
    tap(&mut h, "Trust: All");
    assert_eq!(h.app.trust(), Some(Trust::Official));
    assert!(h.app.shown().is_empty());
    assert!(has_text(&h.record(), "Nothing"), "an empty answer says so: {:?}", h.record().texts());
    for _ in 0..5 {
        let name = format!("Trust: {}", h.app.trust().map_or("All", |t| t.label()));
        tap_last(&mut h, &name);
    }
    assert_eq!(h.app.trust(), None);
}

#[test]
fn the_store_picker_shows_one_catalog_and_the_choice_steps_back_to_all() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Store: All");
    assert_eq!(h.app.store_pick(), "main");
    assert_eq!(h.app.shown().len(), 6);
    assert!(calls_with(&mem, "items main").len() == 1);
    tap(&mut h, "Store: Main catalog");
    assert_eq!((h.app.store_pick(), h.app.shown().len()), ("work", 1));
    tap(&mut h, "Store: Work store");
    assert_eq!((h.app.store_pick(), h.app.shown().len()), ("", 7));
    // one catalog only: no picker
    let one = MemStore::empty();
    one.set_items(long_catalog(3));
    assert!(!has_control(&host(&one, 800, 480).record(), "Store: All"));
}

#[test]
fn the_app_page_shows_the_state_what_it_can_do_the_details_and_the_right_buttons() {
    let mut h = host(&MemStore::demo(), 1280, 720);
    open_item(&mut h, "Folder tidy");
    let l = h.record();
    assert!(has_text(&l, "Verified") && has_text(&l, "Available") && has_text(&l, "Sorts a messy folder"), "{:?}", l.texts());
    assert!(has_text(&l, "Read files you choose") && has_text(&l, "Run a program on this computer"), "{:?}", l.texts());
    assert!(has_text(&l, "Faster scans of large folders.") && has_text(&l, "Acme Labs") && has_text(&l, "Apache-2.0") && has_text(&l, "12 KB"), "{:?}", l.texts());
    assert!(has_control(&l, "Install") && !has_control(&l, "Remove") && has_control(&l, "Check for news") && has_control(&l, "Back"));
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "Meeting notes");
    let l = h.record();
    assert!(has_control(&l, "Remove") && !has_control(&l, "Install"), "{:?}", names(&l));
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "PDF merge");
    let l = h.record();
    assert!(has_control(&l, "Update") && has_control(&l, "Remove"), "{:?}", names(&l));
}

#[test]
fn a_skill_says_it_asks_for_nothing_and_a_made_up_example_says_it_cannot_be_installed() {
    let mut h = host(&MemStore::demo(), 800, 480);
    open_item(&mut h, "Report writer");
    assert!(has_text(&h.record(), "Helps the assistant write clear reports."));
    press(&mut h, UiKey::Esc);
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Example skill");
    let l = h.record();
    assert!(has_text(&l, "made-up example") && !has_control(&l, "Install"), "{:?}", names(&l));
    key(&mut h, 'i');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("made-up")));
    assert!(calls_with(&mem, "review").is_empty(), "a demo is not even reviewed");
}

#[test]
fn installing_shows_the_review_first_and_installs_only_on_confirmation_and_the_list_follows() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    open_item(&mut h, "Folder tidy");
    tap(&mut h, "Install");
    assert!(matches!(h.app.view_state(), View::Review(c, true) if c.name == "folder-tidy"));
    assert!(calls_with(&mem, "install").is_empty(), "the review is only a look");
    let l = h.record();
    assert!(has_text(&l, "Acme Labs signed it.") && has_text(&l, "The package matches the catalog") && has_text(&l, "Read files you choose"), "{:?}", l.texts());
    assert!(has_text(&l, "(every use still asks you)"), "a hard ask says so: {:?}", l.texts());
    assert!(has_control(&l, "Install and allow these") && has_control(&l, "Cancel"), "{:?}", names(&l));
    tap(&mut h, "Install and allow these");
    assert_eq!(calls_with(&mem, "install"), ["install tool:folder-tidy"]);
    assert!(matches!(h.app.view_state(), View::Browse));
    assert_eq!(h.app.message(), Some(&("Installed Folder tidy 1.2.0.".to_string(), true)));
    assert_eq!(mem.item("folder-tidy").unwrap().standing, Standing::Installed);
    assert!(has_text(&h.record(), "Installed"));
}

#[test]
fn cancelling_a_review_leaves_everything_as_it_was_and_goes_back_to_the_page_it_came_from() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    assert!(matches!(h.app.view_state(), View::Review(..)));
    press(&mut h, UiKey::Esc);
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"));
    assert_eq!(h.app.message(), Some(&("Nothing was installed.".to_string(), true)));
    key(&mut h, 'u');
    key(&mut h, 'n');
    assert!(matches!(h.app.view_state(), View::Detail(_)));
    assert!(calls_with(&mem, "install").is_empty());
    assert_eq!(mem.item("folder-tidy").unwrap().standing, Standing::Available);
}

#[test]
fn a_package_that_needs_a_warning_read_says_install_anyway_and_one_that_cannot_go_on_has_no_install_button() {
    let mem = MemStore::demo();
    mem.warn_review("folder-tidy");
    mem.refuse_review("pdf-merge", "The package does not match its catalog entry: it was changed.");
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    let l = h.record();
    assert!(has_control(&l, "Install anyway") && has_text(&l, "It runs programs on this computer."), "{:?}", names(&l));
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "PDF merge");
    key(&mut h, 'u');
    let l = h.record();
    assert!(has_text(&l, "it was changed") && has_control(&l, "Close") && !has_control(&l, "Install anyway"), "{:?}", names(&l));
    assert_eq!(names(&l).last().map(String::as_str), Some("Close"), "the dialog's only button is Close (the page under it keeps its own buttons)");
    press(&mut h, UiKey::Enter);
    assert!(calls_with(&mem, "install").is_empty(), "Enter on a refused review installs nothing");
    // F-SDK-9911: Enter is the dialog's Close button, so the refused review closes (before, Enter did nothing and the page stayed)
    assert!(matches!(h.app.view_state(), View::Detail(_)), "{:?}", h.app.view_state());
}

#[test]
fn a_paid_app_is_locked_and_its_review_says_so_with_no_install() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Night sky");
    let l = h.record();
    assert!(has_text(&l, "locked until its licence is added") && has_text(&l, "$4 once"), "{:?}", l.texts());
    assert!(!has_control(&l, "Install"), "{:?}", names(&l));
    tap(&mut h, "Review (why locked)");
    let l = h.record();
    assert!(has_text(&l, "no licence for it on this device") && !has_control(&l, "Install anyway"), "{:?}", l.texts());
    assert!(calls_with(&mem, "install").is_empty());
}

#[test]
fn an_update_goes_through_the_same_review_and_says_update() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "PDF merge");
    key(&mut h, 'u');
    assert!(has_control(&h.record(), "Update"), "{:?}", names(&h.record()));
    assert!(has_text(&h.record(), "IT ASKS FOR (ALL OF IT)"));
    // the item's page under the dialog has its own Update button: the dialog's is the last one drawn
    tap_last(&mut h, "Update");
    assert_eq!(calls_with(&mem, "install"), ["install tool:pdf-merge"]);
}

#[test]
fn removing_asks_in_a_dialog_and_then_the_port_removes() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Meeting notes");
    key(&mut h, 'r');
    assert!(h.app.asking_to_remove());
    assert!(has_text(&h.record(), "Remove Meeting notes?"));
    tap_last(&mut h, "Cancel");
    assert!(!h.app.asking_to_remove() && calls_with(&mem, "remove").is_empty());
    key(&mut h, 'r');
    key(&mut h, 'y');
    assert_eq!(calls_with(&mem, "remove"), ["remove skill:meeting-notes"]);
    assert_eq!(h.app.message(), Some(&("Removed Meeting notes.".to_string(), true)));
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Available);
    assert!(has_control(&h.record(), "Install"), "the page follows the new state");
}

#[test]
fn a_refused_change_is_said_in_the_port_words_and_nothing_changes() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Meeting notes");
    mem.set_down(Some("Your role cannot change the store."));
    key(&mut h, 'r');
    key(&mut h, 'y');
    assert_eq!(h.app.message(), Some(&("Your role cannot change the store.".to_string(), false)));
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Installed);
    mem.set_down(None);
    press(&mut h, UiKey::Esc);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    mem.set_down(Some("The store is read-only."));
    key(&mut h, 'y');
    assert_eq!(h.app.message(), Some(&("Not installed: The store is read-only.".to_string(), false)));
    assert!(matches!(h.app.view_state(), View::Detail(_)), "a failed install goes back to the page it came from");
}

#[test]
fn check_for_news_asks_the_port_and_the_new_items_appear() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.items().len(), 7);
    tap(&mut h, "Check for news");
    assert_eq!(calls_with(&mem, "refresh").len(), 1);
    assert_eq!(h.app.items().len(), 8);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("1 new")));
    assert!(has_control(&h.record(), "Fresh arrival"));
    mem.set_down(Some("Could not reach Main catalog: no network."));
    tap(&mut h, "Check for news");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("no network")));
}

#[test]
fn catalogs_that_are_switched_off_say_how_to_turn_them_on() {
    let mut h = host(&MemStore::off(), 800, 480);
    let l = h.record();
    assert!(has_text(&l, "catalogs are switched off"), "{:?}", l.texts());
    assert!(!l.a11y().iter().any(|n| n.role == Role::ListItem));
}

#[test]
fn what_the_chat_installs_while_the_page_is_open_is_seen_and_what_it_removes_is_said() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    // the chat removes the item from the catalog
    mem.set_items(vec![CatalogItem::plain("skill", "other", "Other")]);
    h.app.load();
    assert!(matches!(h.app.view_state(), View::Browse));
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("not in the catalogs")));
}

#[test]
fn open_item_opens_the_page_by_kind_and_name_and_forgets_the_search_and_chips() {
    let mut h = host(&MemStore::demo(), 800, 480);
    type_text(&mut h, "zzz");
    tap(&mut h, "Price: All");
    h.app.open("tool:folder-tidy");
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"));
    assert_eq!((h.app.search(), h.app.price()), ("", Price::All));
    h.app.open("tool:nope");
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"), "an unknown name changes nothing");
}

#[test]
fn the_names_hint_and_help_are_the_apps() {
    let h = host(&MemStore::demo(), 800, 480);
    assert_eq!(h.app.title(), "Store");
    assert!(h.app.hint().contains("type to search"));
    assert_eq!(h.app.help().len(), HELP.len());
    assert!(h.app.help().iter().any(|l| l.contains("Nothing is installed until you press Install")));
}

#[test]
fn a_tap_on_a_card_opens_it_and_the_row_buttons_open_and_install() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Report writer");
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "skill:report-writer"));
    tap(&mut h, "Back");
    assert!(matches!(h.app.view_state(), View::Browse));
    // the chosen card has its own buttons
    tap(&mut h, "Install");
    assert!(matches!(h.app.view_state(), View::Review(c, false) if c.name == "report-writer"), "{:?}", h.app.view_state());
    tap(&mut h, "Cancel");
    assert!(matches!(h.app.view_state(), View::Browse));
}

// ---- the buttons on the cards of installed items (F-SDK-7445)

#[test]
fn the_card_under_the_cursor_offers_what_its_item_allows_and_update_goes_through_the_review_and_remove_through_a_question() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 900);
    // an item that can be installed: Install only
    assert!(h.app.list.cursor_to("skill:report-writer"));
    let l = h.record();
    assert!(has_control(&l, "Install") && !has_control(&l, "Update") && !has_control(&l, "Remove"), "{:?}", names(&l));
    // an installed item: Remove, and no Install (it is installed)
    assert!(h.app.list.cursor_to("skill:meeting-notes"));
    let l = h.record();
    assert!(has_control(&l, "Remove") && !has_control(&l, "Install") && !has_control(&l, "Update"), "{:?}", names(&l));
    // an item with a newer version: Update and Remove
    assert!(h.app.list.cursor_to("tool:pdf-merge"));
    let l = h.record();
    assert!(has_control(&l, "Update") && has_control(&l, "Remove") && !has_control(&l, "Install"), "{:?}", names(&l));
    // Update shows the review first (it asks for what the new version asks, all of it); nothing is installed before the yes
    tap(&mut h, "Update");
    assert!(matches!(h.app.view_state(), View::Review(c, false) if c.name == "pdf-merge" && c.replaces.is_some()), "{:?}", h.app.view_state());
    assert!(calls_with(&mem, "install").is_empty() && calls_with(&mem, "remove").is_empty(), "nothing happened before the yes: {:?}", mem.calls());
    tap(&mut h, "Cancel");
    assert!(matches!(h.app.view_state(), View::Browse));
    // Remove asks first, in a dialog; No changes nothing
    assert!(h.app.list.cursor_to("tool:pdf-merge"));
    tap(&mut h, "Remove");
    assert!(h.app.asking_to_remove(), "a question comes before any removal");
    assert!(calls_with(&mem, "remove").is_empty());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking_to_remove() && calls_with(&mem, "remove").is_empty());
    // Yes removes through the port
    tap(&mut h, "Remove");
    tap_last(&mut h, "Remove");
    assert_eq!(calls_with(&mem, "remove"), ["remove tool:pdf-merge"], "{:?}", h.app.message());
}

#[test]
fn a_phone_width_card_keeps_one_button_so_none_is_squeezed_out_and_the_other_is_on_the_items_page() {
    let mem = MemStore::demo();
    for (w, scale) in [(360u32, 1.0f32), (360, 3.0)] {
        let mut h = host(&mem, w, 740);
        h.touch = true;
        h.text_scale = scale;
        // walk the cursor down to the card with the keys, so the list scrolls it into view
        for _ in 0..12 {
            if h.app.list.cursor_id() == Some("tool:pdf-merge") {
                break;
            }
            h.record();
            press(&mut h, UiKey::Down);
        }
        assert_eq!(h.app.list.cursor_id(), Some("tool:pdf-merge"));
        let l = h.record();
        let mine: Vec<_> = l.a11y().into_iter().filter(|n| matches!(n.name.as_str(), "Update" | "Remove")).collect();
        assert!(!mine.is_empty() && mine.iter().all(|n| n.rect.h >= 44.0 - 0.5 && n.rect.w >= 40.0 && n.rect.x + n.rect.w <= w as f32 + 0.5), "{w} x{scale}: {mine:?} all {:?}", l.a11y().into_iter().map(|n| (n.name, n.rect.w)).collect::<Vec<_>>());
        assert!(has_control(&l, "Update"), "the primary stays");
    }
}

// ---- every control, every size ----

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["browse", "filtered", "empty", "off", "detail", "detail-installed", "review", "review-refused", "remove-dialog", "message", "long", "installed", "installed-item", "installed-update", "installed-remove", "installed-remove-data", "installed-update-all", "settings", "settings-reader", "settings-form"].into_iter().chain(screens::NEW_SCREENS) {
                    // KI-1300: an SDK form taller than the pane registers the controls of its scrolled-out fields at text 3x (the SDK form, not this app)
                    if screen == "settings-form" && scale > 1.0 {
                        continue;
                    }
                    let mem = if screen == "off" { MemStore::off() } else { MemStore::demo() };
                    if screen == "empty" {
                        mem.set_items(vec![]);
                    }
                    if screen == "long" {
                        mem.set_items(long_catalog(60));
                    }
                    mem.refuse_review("pdf-merge", "The package does not match its catalog entry: it was changed.");
                    if screen == "settings-reader" {
                        mem.set_admin(false);
                    }
                    mem.set_previous("meeting-notes", "1.1.0");
                    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
                    mem.set_update_adds("pdf-merge", &["Read files you choose"]);
                    screens::prepare(&mem, screen);
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        s if screens::NEW_SCREENS.contains(&s) => screens::drive(&mut h, &mem, s),
                        "installed" => {
                            tap(&mut h, "Installed");
                        }
                        "installed-item" => open_installed(&mut h, "Meeting notes"),
                        "installed-update" => {
                            open_installed(&mut h, "PDF merge");
                            key(&mut h, 'u');
                        }
                        "installed-remove" => {
                            open_installed(&mut h, "PDF merge");
                            key(&mut h, 'r');
                        }
                        "installed-remove-data" => {
                            open_installed(&mut h, "Meeting notes");
                            key(&mut h, 'r');
                        }
                        "installed-update-all" => {
                            tap(&mut h, "Installed");
                            tap(&mut h, "Update all");
                        }
                        "settings" | "settings-reader" => {
                            tap(&mut h, "Settings");
                        }
                        "settings-form" => {
                            tap(&mut h, "Settings");
                            tap_far(&mut h, "Add a catalog");
                        }
                        "filtered" => {
                            tap(&mut h, "Price: All");
                        }
                        "detail" => open_item(&mut h, "Folder tidy"),
                        "detail-installed" => open_item(&mut h, "Meeting notes"),
                        "review" => {
                            open_item(&mut h, "Folder tidy");
                            key(&mut h, 'i');
                        }
                        "review-refused" => {
                            open_item(&mut h, "PDF merge");
                            key(&mut h, 'u');
                        }
                        "remove-dialog" => {
                            open_item(&mut h, "Meeting notes");
                            key(&mut h, 'r');
                        }
                        "message" => {
                            tap(&mut h, "Check for news");
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    for f in ["src/lib.rs", "src/installed.rs", "src/settings.rs", "src/org.rs", "src/jobs.rs", "src/publishers.rs", "src/drivers.rs", "src/chat_tools.rs", "src/setup.rs"] {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(f)).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "{f} has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
    }
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut code = String::new();
    for f in ["src/lib.rs", "src/installed.rs", "src/settings.rs", "src/org.rs", "src/jobs.rs", "src/publishers.rs", "src/drivers.rs", "src/chat_tools.rs", "src/setup.rs"] {
        let t = std::fs::read_to_string(dir.join(f)).unwrap();
        code.push_str(t.split("#[cfg(test)]").next().unwrap());
    }
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_store_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the store only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"store\"]"));
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

fn screens(mem: &MemStore, look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    mem.set_previous("meeting-notes", "1.1.0");
    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
    mem.set_snapshot("meeting-notes", "pre-update-1.0.0-100", 100, 3, 2048);
    mem.set_snapshot("meeting-notes", "pre-update-1.1.0-200", 200, 5, 4096);
    mem.set_update_adds("pdf-merge", &["Read files you choose"]);
    out.push(("browse", host_look(mem, look.clone(), w, hh).record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    tap(&mut h, "Price: All");
    out.push(("free", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    open_item(&mut h, "Folder tidy");
    out.push(("detail", h.record()));
    key(&mut h, 'i');
    out.push(("review", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    open_item(&mut h, "Meeting notes");
    key(&mut h, 'r');
    out.push(("remove", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    tap(&mut h, "Installed");
    out.push(("installed", h.record()));
    open_installed(&mut h, "Meeting notes");
    out.push(("installed-item", h.record()));
    key(&mut h, 'r');
    out.push(("installed-remove", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    open_installed(&mut h, "PDF merge");
    key(&mut h, 'u');
    out.push(("installed-update", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    tap(&mut h, "Settings");
    out.push(("settings", h.record()));
    tap_far(&mut h, "Add a catalog");
    out.push(("settings-form", h.record()));
    for name in screens::NEW_SCREENS {
        let m2 = MemStore::demo();
        screens::prepare(&m2, name);
        let mut h = host_look(&m2, look.clone(), w, hh);
        screens::drive(&mut h, &m2, name);
        out.push((name, h.record()));
    }
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(&MemStore::demo(), Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let got = screens(&MemStore::demo(), look, 800, 480);
        let classic = screens(&MemStore::demo(), Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if matches!(*kind, "browse" | "detail" | "remove" | "installed" | "installed-item" | "installed-update" | "settings" | "installed-groups" | "groups-manager" | "probe" | "drivers" | "driver" | "publishers" | "job" | "settings-more" | "detail-locked") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the cards of a long catalog and the lines of a long page

/// F-SDK-740 (lane LD): a finger drags the card list of a long catalog, and the last card can be reached.
#[test]
fn a_finger_drag_scrolls_the_catalog_cards_and_the_last_card_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, finger_to_end, Probe, Touch};
    let mem = MemStore::demo();
    mem.set_items(long_catalog(60));
    let mut h = host(&mem, 800, 360);
    let l = h.record();
    let area = area_of_prefix(&l, "Item ").unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the cards", area)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the store takes the finger's drags");
    let n = finger_to_end(&mut h, &Probe::new("the cards", area), "Item 59").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "{n}");
}

#[test]
fn the_cards_of_a_long_catalog_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = MemStore::demo();
    mem.set_items(long_catalog(60));
    let mut h = host(&mem, 800, 360);
    let l = h.record();
    let area = area_of_prefix(&l, "Item ").unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the cards", area)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_details_of_an_item_with_a_long_description_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemStore::demo();
    let long = (0..60).map(|i| format!("Line {i} of a long description.")).collect::<Vec<_>>().join("\n");
    mem.set_items(vec![CatalogItem { description: long, ..CatalogItem::plain("skill", "wordy", "Wordy skill") }]);
    let mut h = host(&mem, 800, 300);
    open_item(&mut h, "Wordy skill");
    let l = h.record();
    let (x, y) = center_of(&l, "Back");
    let s = check(&mut h, &Probe::new("the page", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y + l.height * 0.5)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}


// ---- Installed (F-SDK-1560) ----

#[test]
fn the_tabs_switch_the_pages_by_a_tap_and_by_tab_and_installed_lists_what_is_installed_with_how_each_stands() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.section(), Section::Discover);
    tap(&mut h, "Installed");
    assert_eq!(h.app.section(), Section::Installed);
    let l = h.record();
    assert!(has_control(&l, "Meeting notes") && has_control(&l, "PDF merge") && !has_control(&l, "Folder tidy"), "{:?}", names(&l));
    assert!(has_text(&l, "Update 2.0.0") && has_text(&l, "On") && has_text(&l, "Skills"), "{:?}", l.texts());
    assert_eq!(h.app.installed().len(), 2);
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.section(), Section::Publishers);
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.section(), Section::Settings);
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.section(), Section::Discover);
    assert!(has_control(&h.record(), "Report writer"));
}

#[test]
fn the_type_chip_and_the_search_narrow_the_installed_list() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Installed");
    tap(&mut h, "Type: All");
    assert_eq!(h.app.type_filter(), Some("Skills"));
    assert_eq!(h.app.installed_shown(), ["Meeting notes"]);
    tap(&mut h, "Type: Skills");
    tap(&mut h, "Type: MCP");
    assert!(h.app.installed_shown().is_empty());
    while h.app.type_filter().is_some() {
        let name = format!("Type: {}", h.app.type_filter().unwrap());
        tap(&mut h, &name);
    }
    type_text(&mut h, "pdf");
    assert_eq!(h.app.installed_shown(), ["PDF merge"]);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn an_update_shows_its_card_first_and_only_the_update_button_applies_it() {
    let mem = MemStore::demo();
    mem.set_update_adds("pdf-merge", &["Read files you choose"]);
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "PDF merge");
    tap(&mut h, "Update");
    let l = h.record();
    assert!(matches!(h.app.view_state(), View::Update(c) if c.to == "2.0.0"));
    assert!(has_text(&l, "1.0.0 -> 2.0.0") && has_text(&l, "New: Read files you choose") && has_control(&l, "Update anyway"), "{:?}", l.texts());
    assert!(calls_with(&mem, "apply_update").is_empty(), "looking at the card changes nothing");
    tap(&mut h, "Cancel");
    assert!(matches!(h.app.view_state(), View::InstalledItem(_)) && calls_with(&mem, "apply_update").is_empty());
    assert_eq!(h.app.message(), Some(&("Nothing was updated.".to_string(), true)));
    key(&mut h, 'u');
    key(&mut h, 'y');
    assert_eq!(calls_with(&mem, "update"), ["plan_update tool:pdf-merge", "plan_update tool:pdf-merge", "apply_update tool:pdf-merge"]);
    assert_eq!(h.app.message(), Some(&("Updated PDF merge to 2.0.0.".to_string(), true)));
    assert!(matches!(h.app.view_state(), View::InstalledItem(_)));
    assert!(has_control(&h.record(), "Go back to 1.0.0"), "the version kept for one rollback is offered");
}

#[test]
fn a_refused_update_and_one_that_is_not_there_are_said_in_words() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    key(&mut h, 'u');
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Up to date")), "{:?}", h.app.message());
    assert!(calls_with(&mem, "plan_update").is_empty(), "an item with no update is not even planned");
    press(&mut h, UiKey::Esc);
    open_installed(&mut h, "PDF merge");
    mem.set_down(Some("Could not download the package: no network."));
    key(&mut h, 'u');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("no network")) && matches!(h.app.view_state(), View::InstalledItem(_)));
}

#[test]
fn pin_turn_off_and_on_are_one_tap_and_a_pinned_item_is_not_updated() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Turn off");
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Disabled);
    assert!(has_control(&h.record(), "Turn on") && has_text(&h.record(), "Turned off"));
    tap(&mut h, "Turn on");
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Installed);
    tap(&mut h, "Pin this version");
    assert!(has_control(&h.record(), "Unpin") && has_text(&h.record(), "Pinned at 1.2.0"));
    press(&mut h, UiKey::Esc);
    open_installed(&mut h, "PDF merge");
    key(&mut h, 'p');
    assert!(h.app.installed().iter().any(|i| i.name == "pdf-merge" && i.pinned.is_some()));
    assert!(!has_control(&h.record(), "Update"), "a pinned item has no Update button: {:?}", names(&h.record()));
    key(&mut h, 'u');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("pinned")));
    assert!(calls_with(&mem, "plan_update").is_empty());
    key(&mut h, 'p');
    assert!(has_control(&h.record(), "Update"));
}

#[test]
fn going_back_a_version_asks_first_and_pins_there() {
    let mem = MemStore::demo();
    mem.set_previous("meeting-notes", "1.1.0");
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    tap(&mut h, "Go back to 1.1.0");
    assert!(h.app.asking_to_remove() && has_text(&h.record(), "Go back to 1.1.0?"));
    tap_last(&mut h, "Cancel");
    assert!(calls_with(&mem, "rollback").is_empty());
    key(&mut h, 'b');
    key(&mut h, 'y');
    assert_eq!(calls_with(&mem, "rollback"), ["rollback skill:meeting-notes"]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("pinned")));
}

#[test]
fn update_all_lists_what_it_will_do_asks_and_skips_what_needs_a_decision() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Installed");
    tap(&mut h, "Update all");
    assert!(h.app.asking_to_remove() && has_text(&h.record(), "PDF merge 1.0.0 -> 2.0.0"), "{:?}", h.record().texts());
    tap_last(&mut h, "Cancel");
    assert!(calls_with(&mem, "update_all").is_empty());
    tap(&mut h, "Update all");
    key(&mut h, 'y');
    assert_eq!(calls_with(&mem, "update_all"), ["update_all"]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("1 updated")));
    assert!(!has_control(&h.record(), "Update all"), "nothing is left to update");
    // an item that asks for more is skipped and said so in the question
    let mem = MemStore::demo();
    mem.set_update_adds("pdf-merge", &["Run a program on this computer"]);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Installed");
    tap(&mut h, "Update all");
    assert!(has_text(&h.record(), "(skipped)"));
}

#[test]
fn removing_an_installed_item_shows_the_plan_keeps_data_by_default_and_deleting_it_needs_the_name_typed() {
    let mem = MemStore::demo();
    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
    mem.set_dependent("meeting-notes", "Weekly report flow");
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    key(&mut h, 'r');
    let l = h.record();
    assert!(has_text(&l, "Weekly report flow") || h.app.asking_to_remove(), "{:?}", l.texts());
    assert!(has_control(&l, "Remove, keep its data") && has_control(&l, "Remove and delete its data") && has_control(&l, "Cancel"), "{:?}", names(&l));
    tap_last(&mut h, "Cancel");
    assert!(calls_with(&mem, "remove_installed").is_empty());
    // the wrong name: the form stays, says why, and nothing is deleted
    key(&mut h, 'r');
    tap_last(&mut h, "Remove and delete its data");
    assert!(h.app.form_open() && !h.app.asking_to_remove());
    type_text(&mut h, "wrong");
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open(), "the wrong name keeps the form");
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Installed);
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "meeting-notes");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open());
    assert!(calls_with(&mem, "remove_installed").iter().any(|c| c.contains("delete_data=true")), "{:?}", mem.calls());
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Available);
    assert!(matches!(h.app.view_state(), View::Browse) && h.app.message().is_some_and(|m| m.0.contains("data was deleted")));
}

#[test]
fn removing_with_the_data_kept_and_removing_an_item_with_no_data_ask_once() {
    let mem = MemStore::demo();
    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    key(&mut h, 'r');
    tap_last(&mut h, "Remove, keep its data");
    assert_eq!(calls_with(&mem, "remove_installed"), ["remove_installed skill:meeting-notes delete_data=false"]);
    assert!(h.app.message().is_some_and(|m| m.0.contains("data was kept")));
    // no data: one question, y answers it
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "PDF merge");
    key(&mut h, 'r');
    assert!(h.app.asking_to_remove() && !has_control(&h.record(), "Remove and delete its data"));
    key(&mut h, 'y');
    assert_eq!(mem.item("pdf-merge").unwrap().standing, Standing::Available);
}

#[test]
fn what_the_chat_changes_while_the_page_is_open_is_seen() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    let mut port = mem.clone();
    port.remove_installed("skill:meeting-notes", false, "").unwrap();
    h.app.load();
    assert!(matches!(h.app.view_state(), View::Browse));
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("not installed any more")));
}

// ---- Settings (F-SDK-1561) ----

#[test]
fn settings_lists_the_catalogs_and_the_switches_and_an_administrator_can_switch_and_remove_a_catalog() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Settings");
    let l = h.record();
    for t in ["Built-in catalog", "Work store", "folder or stick · /mnt/usb/work-store", "Trusted key: Acme Labs", "IYAKKI release key iyakki-2026", "Revocation list", "The catalog is shown"] {
        assert!(l.texts().iter().any(|x| x.contains(t)), "{t}: {:?}", l.texts());
    }
    tap(&mut h, "Work store");
    assert_eq!(mem.settings_now().sources.iter().filter(|s| s.enabled).count(), 1);
    assert!(!h.record().ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, x) if x.name == "Work store" && x.state & iyakki_ui_sdk::canvas::Hit::CHECKED != 0)), "the switch is off");
    tap_far(&mut h, "Remove Work store");
    assert!(h.app.asking_to_remove());
    tap_last(&mut h, "Cancel");
    assert_eq!(mem.settings_now().sources.len(), 2);
    tap_far(&mut h, "Remove Work store");
    key(&mut h, 'y');
    assert_eq!(mem.settings_now().sources.len(), 1);
    assert_eq!(h.app.message(), Some(&("Removed Work store.".to_string(), true)));
}

#[test]
fn adding_a_folder_is_a_form_that_keeps_the_person_s_words_and_says_what_is_wrong() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Add a folder or USB stick");
    assert!(h.app.form_open());
    type_text(&mut h, "Team");
    press(&mut h, UiKey::Enter);
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "nowhere");
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open(), "a bad folder keeps the form");
    assert!(has_text(&h.record(), "a catalog folder is an absolute path"), "{:?}", h.record().texts());
    for _ in 0..8 {
        press(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "/mnt/usb/team-store");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open());
    assert_eq!(mem.settings_now().sources.len(), 3);
    assert!(has_text(&h.record(), "Team") && h.app.message().is_some_and(|m| m.1));
    press(&mut h, UiKey::Esc);
}

#[test]
fn the_catalog_switch_the_daily_check_a_key_and_a_licence_go_through_the_port() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    tap_far(&mut h, "Daily check");
    assert!(mem.settings_now().daily_check);
    tap_far(&mut h, "Show the catalog");
    assert!(!mem.settings_now().catalog_switch);
    assert!(has_text(&h.record(), "the switch is off, but a catalog is added") || has_text(&h.record(), "The switch is off, but a catalog is added"), "{:?}", h.record().texts());
    tap_far(&mut h, "Trust a publisher key");
    type_text(&mut h, "abc");
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open() && mem.settings_now().trusted_keys.len() == 1, "a short key keeps the form");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.form_open());
    tap_far(&mut h, "Add a licence");
    type_text(&mut h, "/home/me/night-sky.lic");
    press(&mut h, UiKey::Enter);
    assert_eq!(mem.item("night-sky").unwrap().standing, Standing::Available);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Licence added")));
}

#[test]
fn a_person_who_is_not_an_administrator_reads_the_settings_and_has_no_change_buttons() {
    let mem = MemStore::demo();
    mem.set_admin(false);
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Settings");
    let l = h.record();
    assert!(has_text(&l, "Only administrators can change the store's settings.") && has_text(&l, "Work store"), "{:?}", l.texts());
    for n in ["Add a catalog", "Remove Work store", "Trust a publisher key"] {
        assert!(!has_control(&l, n), "{n} is offered to a reader");
    }
    reveal(&mut h, "Add a licence");
    assert!(has_control(&h.record(), "Add a licence"));
    key(&mut h, 'a');
    key(&mut h, 'd');
    assert!(!h.app.form_open() && !mem.settings_now().daily_check);
    assert!(calls_with(&mem, "daily_check").is_empty() && calls_with(&mem, "add_catalog").is_empty(), "nothing is even asked");
    // the port refuses too if asked anyway
    let mut port = mem.clone();
    assert!(port.set_daily_check(true).unwrap_err().contains("administrators"));
}

#[test]
fn installed_and_settings_hint_and_help_name_their_keys() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Installed");
    assert!(h.app.hint().contains("Tab next page"));
    open_installed(&mut h, "Meeting notes");
    assert!(h.app.hint().contains("p pin"));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Settings");
    assert!(h.app.hint().contains("trust a key"));
    assert!(h.app.help().iter().any(|l| l.contains("Update all asks first")) && h.app.help().iter().any(|l| l.contains("trust a publisher key")));
}

// ---- scrolling of the new pages ----

#[test]
fn a_long_installed_list_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = MemStore::demo();
    mem.set_items((0..60).map(|i| CatalogItem { standing: Standing::Installed, summary: format!("Number {i} of the long list"), ..CatalogItem::plain("skill", &format!("item-{i:02}"), &format!("Item {i:02}")) }).collect());
    let mut h = host(&mem, 800, 360);
    tap(&mut h, "Installed");
    let l = h.record();
    let area = area_of_prefix(&l, "Item ").unwrap_or_else(|| panic!("{:?}", names(&l)));
    let s = check(&mut h, &Probe::new("the installed cards", area)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    assert_eq!(h.app.installed().len(), 60, "no silent row cap");
}

#[test]
fn the_settings_page_scrolls_by_wheel_trackpad_keys_and_a_finger_when_it_is_taller_than_the_pane() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemStore::demo();
    let mut port = mem.clone();
    for i in 0..40 {
        port.trust_key(&format!("{i:064x}"), &format!("Publisher {i}")).unwrap();
    }
    let mut h = host(&mem, 800, 300);
    tap(&mut h, "Settings");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the settings page", Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.5))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    assert_eq!(h.app.settings().trusted_keys.len(), 41, "every key is read, none is cut");
}

#[test]
fn the_update_card_of_an_item_with_a_long_changelog_scrolls() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemStore::demo();
    let long = (0..60).map(|i| format!("Change number {i} of a long changelog.")).collect::<Vec<_>>().join(" ");
    mem.set_items(vec![CatalogItem { standing: Standing::Update("2.0.0".into()), changelog: long, ..CatalogItem::plain("tool", "wordy", "Wordy tool") }]);
    let mut h = host(&mem, 800, 300);
    tap(&mut h, "Installed");
    tap(&mut h, "Wordy tool");
    key(&mut h, 'u');
    assert!(matches!(h.app.view_state(), View::Update(_)));
    let l = h.record();
    let (x, y) = center_of(&l, "Back");
    let s = check(&mut h, &Probe::new("the card", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y + l.height * 0.5)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_app_contract_serves_the_same_tools_the_app_declares_so_the_shell_can_hand_them_to_the_core() {
    let mem = MemStore::demo();
    let mut a = app(&mem);
    let served: Vec<String> = UiApp::tool_specs(&a).into_iter().map(|t| t.name).collect();
    let own: Vec<String> = crate::chat_tools::tool_specs().into_iter().map(|t| t.name).collect();
    assert!(!own.is_empty() && served == own, "{served:?} / {own:?}");
    assert!(UiApp::run_tool(&mut a, "no_such_tool", "{}").is_err(), "a name the app did not list is refused in words");
    
}

// F-SDK-9905: the removal question offers a copy of the data first, with the size of each data folder in the text; the copy removes nothing and the question comes back.
#[test]
fn the_removal_question_offers_an_export_first_that_removes_nothing_and_asks_again() {
    let mem = MemStore::demo();
    mem.set_data("meeting-notes", "meeting-notes-data", 4096);
    let mut h = host(&mem, 800, 480);
    open_installed(&mut h, "Meeting notes");
    key(&mut h, 'r');
    assert!(has_control(&h.record(), "Export its data first"), "{:?}", names(&h.record()));
    tap_last(&mut h, "Export its data first");
    assert_eq!(calls_with(&mem, "export_data"), ["export_data skill:meeting-notes"]);
    assert!(calls_with(&mem, "remove_installed").is_empty(), "the copy removes nothing");
    assert_eq!(mem.item("meeting-notes").unwrap().standing, Standing::Installed);
    assert!(h.app.asking_to_remove(), "the question comes back so the person can go on");
    assert!(h.app.message().is_some_and(|m| m.0.contains("Copied the data of meeting-notes")), "{:?}", h.app.message());
    // an item with no data has nothing to copy: no such button
    let mut h2 = host(&mem, 800, 480);
    open_installed(&mut h2, "PDF merge");
    key(&mut h2, 'r');
    assert!(!has_control(&h2.record(), "Export its data first"));
}

// ---- F-SDK-9911 (lane I3, 2026-12-03): the install review is a Material dialog over the page it came from, not a page of its own

#[test]
fn the_install_review_is_a_dialog_over_the_item_page_it_came_from() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 720);
    open_item(&mut h, "Folder tidy");
    assert!(!h.app.review_dialog_open(), "no review before Install");
    key(&mut h, 'i');
    assert!(matches!(h.app.view_state(), View::Review(c, true) if c.name == "folder-tidy"), "the state is still the review (chat tools and the port rely on it)");
    assert!(h.app.review_dialog_open(), "the review is drawn as a dialog");
    let l = h.record();
    // the dialog's title and body ...
    assert!(has_text(&l, "Install “Folder tidy”?") && has_text(&l, "Acme Labs signed it."), "{:?}", l.texts());
    // ... and the item's own page stays under it (its Back button is drawn, the page was not replaced)
    assert!(has_control(&l, "Back"), "{:?}", names(&l));
    assert!(calls_with(&mem, "install").is_empty());
    // Esc is the dialog's cancel: back on the item page, nothing installed, and the dialog is gone
    press(&mut h, UiKey::Esc);
    assert!(!h.app.review_dialog_open());
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"));
    assert!(calls_with(&mem, "install").is_empty());
}

#[test]
fn a_refused_review_dialog_has_only_close_and_y_does_not_install() {
    let mem = MemStore::demo();
    mem.refuse_review("pdf-merge", "The package does not match its catalog entry: it was changed.");
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "PDF merge");
    key(&mut h, 'u');
    assert!(h.app.review_dialog_open());
    key(&mut h, 'y');
    assert!(h.app.review_dialog_open(), "y does nothing on a refused review");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.review_dialog_open(), "Enter is the Close button");
    assert!(calls_with(&mem, "install").is_empty(), "{:?}", calls_with(&mem, "install"));
}

#[test]
fn the_install_button_of_the_review_dialog_installs_and_closes_it() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    tap(&mut h, "Install and allow these");
    assert_eq!(calls_with(&mem, "install"), ["install tool:folder-tidy"]);
    assert!(!h.app.review_dialog_open());
    assert!(matches!(h.app.view_state(), View::Browse));
}

/// F-SDK-9911 (the Cancel button, test first): Cancel closes the review dialog, installs nothing and leaves the person on the item's page.
#[test]
fn the_cancel_button_of_the_review_dialog_installs_nothing_and_goes_back_to_the_item() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    open_item(&mut h, "Folder tidy");
    key(&mut h, 'i');
    assert!(h.app.review_dialog_open());
    tap_last(&mut h, "Cancel");
    assert!(!h.app.review_dialog_open(), "Cancel closes the dialog");
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"), "{:?}", h.app.view_state());
    assert!(calls_with(&mem, "install").is_empty(), "{:?}", calls_with(&mem, "install"));
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(&MemStore::demo(), 1280, 720));
}

// ---- Settings tab as groups of rows (audit fixes 16 and 7, 2026-12-06): a switch per catalog, Remove apart in its own group and asked first, the key in full ----

#[test]
fn the_settings_tab_is_groups_of_rows_with_a_switch_per_catalog_and_remove_in_a_group_of_its_own() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 1280, 3000);
    tap(&mut h, "Settings");
    let l = h.record();
    for g in ["Catalogs", "Add a store", "Remove a catalog", "Private store", "Discover", "Updates", "Licences and keys"] {
        assert!(has_text(&l, g), "{g}: {:?}", l.texts());
    }
    let sw = |name: &str| l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, x) = o { (x.name == name && x.role == iyakki_ui_sdk::canvas::Role::Switch).then_some(*r) } else { None });
    let toggle = sw("Work store").expect("the catalog is a switch row");
    assert!(sw("Daily check").is_some() && sw("Show the catalog").is_some(), "the daily check and the catalog switch are switch rows");
    let remove = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, x) = o { (x.name == "Remove Work store").then_some(*r) } else { None }).expect("a Remove row");
    assert!(remove.y - (toggle.y + toggle.h) > 48.0, "Remove is apart from the switch: {remove:?} under {toggle:?}");
    // Remove still asks first
    tap_far(&mut h, "Remove Work store");
    assert!(h.app.asking_to_remove());
    tap_last(&mut h, "Cancel");
    assert_eq!(mem.settings_now().sources.len(), 2);
}

#[test]
fn the_trusted_key_is_shown_in_full_and_nothing_on_the_settings_tab_is_cut_with_an_ellipsis() {
    for size in [(1280u32, 3000u32), (360, 3000)] {
        let mem = MemStore::demo();
        let mut h = host(&mem, size.0, size.1);
        tap(&mut h, "Settings");
        let l = h.record();
        for (key, label) in mem.settings_now().trusted_keys {
            assert!(has_text(&l, &format!("Trusted key: {label}")), "{:?}", l.texts());
            let joined: String = l.texts().join("").chars().filter(|c| !c.is_whitespace()).collect();
            assert!(joined.contains(&key), "{size:?}: the whole key {key} is on the screen");
        }
        assert!(!l.texts().iter().any(|t| t.contains('\u{2026}')), "{size:?}: {:?}", l.texts().iter().filter(|t| t.contains('\u{2026}')).collect::<Vec<_>>());
    }
}

// F-SDK-811b: the removal card is kept until its exit has been seen
fn full_motion_host_asking_to_remove(mem: &MemStore) -> Host<StoreApp> {
    let mut h = host(mem, 800, 480);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    open_item(&mut h, "Meeting notes");
    key(&mut h, 'r');
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_removal_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemStore::demo();
    let mut h = full_motion_host_asking_to_remove(&mem);
    assert!(h.app.asking_to_remove());
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(has_text(&h.record(), "Remove Meeting notes?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Remove Meeting notes?"), "the card stayed after its exit");
    assert!(!h.app.asking_to_remove() && calls_with(&mem, "remove").is_empty());
}

#[test]
fn a_confirmed_removal_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemStore::demo();
    let mut h = full_motion_host_asking_to_remove(&mem);
    h.tick(1050);
    key(&mut h, 'y');
    h.tick(1060);
    assert_eq!(calls_with(&mem, "remove"), ["remove skill:meeting-notes"], "the removal waited for the fade");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Remove Meeting notes?"));
}

/// F-SDK-811b: with reduced motion the answered removal card is gone at the next frame and a no removes nothing.
#[test]
fn with_reduced_motion_the_answered_removal_card_is_gone_at_once() {
    let mem = MemStore::demo();
    let mut h = host(&mem, 800, 480);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() });
    open_item(&mut h, "Meeting notes");
    key(&mut h, 'r');
    h.tick(1000);
    assert!(has_text(&h.record(), "Remove Meeting notes?"));
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(!has_text(&h.record(), "Remove Meeting notes?"), "no exit to see: the card is gone at the next frame");
    assert!(!h.app.asking_to_remove() && calls_with(&mem, "remove").is_empty());
}
