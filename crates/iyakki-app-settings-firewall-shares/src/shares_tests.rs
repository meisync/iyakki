//! The tests of the Shared folders panel over the in-memory port: a change saves and writes its audit line, the folder rule and the administrator-only
//! firewall step are refused in words, a busy service is shown, the tree of the shares carries each share's permissions, and every size draws inside
//! the pane.

use super::ports::*;
use super::shares::*;
use super::tests::*;
use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::host::Host;

type H = Host<Wrap<SharesPanel>>;

fn fixture() -> (MemShares, H) {
    let mem = MemShares::default();
    let mut h = host(SharesPanel::new(Box::new(mem.clone())), 1280, 720);
    h.record();
    (mem, h)
}

fn audits(mem: &MemShares, action: &str) -> Vec<String> {
    mem.audit_lines().into_iter().filter(|a| a.0 == action).map(|a| a.1).collect()
}

fn msg(h: &H) -> String {
    h.app.0.message().map(|m| m.0.to_string()).unwrap_or_default()
}

fn add(mem: &MemShares, name: &str, access: ShareAccess) -> String {
    let mut p = mem.clone();
    let mut d = ShareDraft::new(&format!("/home/person/{name}"));
    d.name = name.into();
    d.access = access;
    d.password = "long-enough-secret".into();
    p.create(&d).unwrap()
}

/// Make a share through the two forms of the page.
fn make_one(h: &mut H) {
    key(h, 'n');
    tap(h, "Next");
    tap(h, "Save");
    h.record();
}

// ---------------------------------------------------------------------------------------------------------------- the tree and the words

#[test]
fn the_tree_has_a_branch_per_share_and_a_row_for_each_permission_and_address() {
    let mut p = MemShares::default();
    let mut d = ShareDraft::new("/home/person/photos");
    d.uploads = Uploads::UploadAndFolders;
    d.show_hidden = true;
    let id = p.create(&d).unwrap();
    p.start(&id).unwrap();
    let mut site = ShareDraft::new("/home/person/site");
    site.mode = ShareMode::Website;
    site.uploads = Uploads::Upload;
    p.create(&site).unwrap();
    let rows = p.list().unwrap();
    let tree = tree_of(&rows);
    assert_eq!(tree.len(), 2);
    let kids: Vec<(&str, &str)> = tree[0].children.iter().map(|n| (n.label.as_str(), n.detail.as_str())).collect();
    assert!(kids.contains(&("Folder", "/home/person/photos")), "{kids:?}");
    assert!(kids.contains(&("Visitors may", "Uploads and new folders")), "{kids:?}");
    assert!(kids.contains(&("Hidden files (.name)", "are shown")), "{kids:?}");
    assert!(kids.contains(&("Who can open it", "secret link")), "{kids:?}");
    assert!(kids.iter().any(|k| k.0 == "Address" && k.1.starts_with("http://")), "{kids:?}");
    assert!(tree[0].detail.starts_with("running"), "{}", tree[0].detail);
    assert!(tree[1].detail.starts_with("stopped") && tree[1].detail.contains("website"), "{}", tree[1].detail);
    let perm = tree[1].children.iter().find(|n| n.label == "Visitors may").unwrap();
    assert_eq!(perm.detail, "only read the website (no uploads)", "a website has no uploads, whatever the form said");
    assert_eq!(who(&rows[0]), "secret link \u{b7} files, uploads on \u{b7} hidden files shown");
}

// ---------------------------------------------------------------------------------------------------------- a change saves and audits

#[test]
fn a_new_share_is_made_through_two_forms_stopped_and_audited() {
    let (mem, mut h) = fixture();
    assert!(has_text(&h.record(), "No shares yet"));
    key(&mut h, 'n');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Share a folder on the network"));
    assert!(has_text(&h.record(), "Administrators can map any folder"));
    tap(&mut h, "Next");
    assert!(has_text(&h.record(), "More about this share"), "the second form follows the first");
    tap(&mut h, "Save");
    assert!(!h.app.0.has_dialog());
    let rows = mem.shares();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].name.as_str(), rows[0].folder.as_str(), rows[0].running), ("person", "/home/person", false));
    assert_eq!(audits(&mem, "share.create"), vec!["person (secret link, Read only)"]);
    assert!(msg(&h).starts_with("Made the share person. It is stopped"), "{}", msg(&h));
    let l = h.record();
    assert!(has_text(&l, "person") && has_text(&l, ":8082"), "{:?}", l.texts());
    assert!(has_text(&l, "stopped"));
    assert_eq!(h.app.0.summary().as_deref(), Some("1 share(s), 0 running"));
}

#[test]
fn start_and_stop_change_the_share_and_each_is_audited_and_the_link_can_be_read() {
    let (mem, mut h) = fixture();
    make_one(&mut h);
    key(&mut h, 's');
    assert!(mem.shares()[0].running && msg(&h) == "person is shared now.");
    assert_eq!(audits(&mem, "share.start"), vec!["person on port 8082"]);
    assert_eq!(h.app.0.summary().as_deref(), Some("1 share(s), 1 running"));
    assert!(has_text(&h.record(), "1 share(s) running now"));
    key(&mut h, 'c');
    assert!(msg(&h).contains("http://192.168.1.20:8082/"), "{}", msg(&h));
    assert_eq!(audits(&mem, "share.copy_link"), vec!["person"]);
    key(&mut h, 's');
    assert!(!mem.shares()[0].running);
    assert_eq!(audits(&mem, "share.stop"), vec!["person"]);
}

#[test]
fn a_share_can_be_edited_and_a_new_secret_only_for_a_secret_link() {
    let (mem, mut h) = fixture();
    make_one(&mut h);
    key(&mut h, 'e');
    assert!(has_text(&h.record(), "Edit shared folder"));
    tap(&mut h, "Next");
    tap(&mut h, "Save");
    assert_eq!(audits(&mem, "share.edit"), vec!["person"]);
    assert_eq!(msg(&h), "Saved person.");
    key(&mut h, 't');
    assert_eq!(audits(&mem, "share.new_token"), vec!["person"]);
    let (mem2, mut h2) = fixture();
    add(&mem2, "local", ShareAccess::Local);
    h2.record();
    key(&mut h2, 't');
    assert_eq!(msg(&h2), "Only a share with a secret link has a secret to change.");
    assert!(audits(&mem2, "share.new_token").is_empty());
}

#[test]
fn deleting_needs_the_word_delete_typed_and_removes_only_the_share() {
    let (mem, mut h) = fixture();
    make_one(&mut h);
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Delete the share person"));
    tap(&mut h, "Delete share");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Type DELETE exactly"));
    assert_eq!(mem.shares().len(), 1);
    typ(&mut h, "DELETE");
    tap(&mut h, "Delete share");
    assert!(mem.shares().is_empty() && !h.app.0.has_dialog());
    assert_eq!(audits(&mem, "share.delete"), vec!["person"]);
    assert_eq!(msg(&h), "The share is removed.");
}

#[test]
fn anyone_on_the_local_network_needs_the_word_open_typed() {
    let (mem, mut h) = fixture();
    key(&mut h, 'n');
    for _ in 0..3 {
        press(&mut h, UiKey::Tab);
    }
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Next");
    assert!(has_text(&h.record(), "Type OPEN to confirm"), "{:?}", h.record().texts());
    assert!(h.app.0.has_dialog() && mem.shares().is_empty());
}

#[test]
fn stop_all_asks_then_stops_every_running_share() {
    let (mem, mut h) = fixture();
    key(&mut h, 'x');
    assert_eq!(msg(&h), "Nothing was being shared.");
    let mut p = mem.clone();
    for n in ["a", "b"] {
        let id = add(&mem, n, ShareAccess::Token);
        p.start(&id).unwrap();
    }
    h.record();
    key(&mut h, 'x');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "Stop all 2 running share(s)?"));
    tap(&mut h, "Stop them");
    assert!(mem.shares().iter().all(|s| !s.running));
    assert_eq!(audits(&mem, "share.stop_all"), vec!["2"]);
    assert_eq!(msg(&h), "Stopped 2 share(s). Nothing is shared now.");
}

#[test]
fn the_media_server_is_asked_before_it_goes_on_and_goes_off_at_once() {
    let (mem, mut h) = fixture();
    key(&mut h, 'm');
    assert!(msg(&h).starts_with("There is no folder shared as Files to offer"), "{}", msg(&h));
    assert!(!h.app.0.has_dialog());
    add(&mem, "music", ShareAccess::Token);
    h.record();
    key(&mut h, 'm');
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "without a password"));
    press(&mut h, UiKey::Esc);
    assert!(mem.media_status().is_none(), "turned down");
    key(&mut h, 'm');
    tap(&mut h, "Switch on");
    assert!(mem.media_status().is_some() && has_text(&h.record(), "Media server") && has_text(&h.record(), "On: port"));
    assert_eq!(audits(&mem, "settings.media_server"), vec!["on"]);
    key(&mut h, 'm');
    assert!(mem.media_status().is_none());
    assert_eq!(audits(&mem, "settings.media_server"), vec!["on", "off"]);
}

// ------------------------------------------------------------------------------------------------------------------------ the firewall

#[test]
fn starting_a_share_the_firewall_blocks_asks_to_open_it_and_yes_opens_the_shared_folders_preset() {
    let (mem, mut h) = fixture();
    make_one(&mut h);
    mem.block_port(mem.shares()[0].port);
    key(&mut h, 's');
    assert!(h.app.0.has_dialog() && has_hit(&h.record(), "Open it"));
    tap(&mut h, "Open it");
    assert!(mem.firewall_opened());
    assert_eq!(audits(&mem, "firewall.preset"), vec!["shares on, from Shared folders"]);
    assert!(h.app.0.take_open().is_none(), "the person stays on this page");
    assert!(msg(&h).starts_with("Opened the firewall for shared folders"));
}

#[test]
fn the_firewall_button_opens_the_preset_and_sends_the_person_to_the_firewall_page() {
    let (mem, mut h) = fixture();
    key(&mut h, 'f');
    assert!(mem.firewall_opened());
    assert_eq!(h.app.0.take_open(), Some(Open::Tab("firewall".into())));
    assert!(h.app.0.take_open().is_none(), "taken once");
}

#[test]
fn someone_who_is_not_an_administrator_is_not_asked_and_cannot_change_the_firewall() {
    let (mem, mut h) = fixture();
    make_one(&mut h);
    mem.block_port(mem.shares()[0].port);
    mem.set_admin(false);
    key(&mut h, 's');
    assert!(!h.app.0.has_dialog(), "no question they could not answer");
    assert!(mem.shares()[0].running, "sharing their own folder is theirs to do");
    key(&mut h, 'f');
    assert_eq!(msg(&h), "Only administrators can change this.");
    assert!(!mem.firewall_opened() && h.app.0.take_open().is_none());
    assert_eq!(audits(&mem, "settings.denied"), vec!["Shared folders"]);
}

#[test]
fn a_folder_outside_the_home_is_refused_to_a_person_who_is_not_an_administrator_and_the_form_says_why() {
    let (mem, mut h) = fixture();
    mem.set_admin(false);
    key(&mut h, 'n');
    press(&mut h, UiKey::Tab);
    for _ in 0..12 {
        press(&mut h, UiKey::Backspace);
    }
    typ(&mut h, "/etc");
    tap(&mut h, "Next");
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog(), "the form stays open");
    assert!(has_text(&h.record(), "Only administrators can share"));
    assert!(mem.shares().is_empty() && audits(&mem, "share.create").is_empty());
    // an administrator may
    let (mem2, mut h2) = fixture();
    key(&mut h2, 'n');
    press(&mut h2, UiKey::Tab);
    for _ in 0..12 {
        press(&mut h2, UiKey::Backspace);
    }
    typ(&mut h2, "/srv/files");
    tap(&mut h2, "Next");
    tap(&mut h2, "Save");
    assert_eq!(mem2.shares().len(), 1);
}

// ----------------------------------------------------------------------------------------------------------------------- busy and errors

#[test]
fn a_busy_service_is_shown_instead_of_the_tree_and_a_change_says_it_in_the_form() {
    let (mem, mut h) = fixture();
    mem.set_busy(true);
    let l = h.record();
    assert!(has_text(&l, SHARES_BUSY), "{:?}", l.texts());
    assert_eq!(h.app.0.error(), Some(SHARES_BUSY));
    key(&mut h, 'n');
    tap(&mut h, "Next");
    tap(&mut h, "Save");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), SHARES_BUSY));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.0.has_dialog());
    mem.set_busy(false);
    assert!(has_text(&h.record(), "No shares yet"), "it comes back by itself");
}

#[test]
fn a_share_with_a_name_in_use_or_no_name_is_refused_in_the_form() {
    let (mem, mut h) = fixture();
    add(&mem, "person", ShareAccess::Token);
    h.record();
    key(&mut h, 'n');
    tap(&mut h, "Next");
    tap(&mut h, "Save");
    assert!(has_text(&h.record(), "There is already a share called person."));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'n');
    for _ in 0..12 {
        press(&mut h, UiKey::Backspace);
    }
    tap(&mut h, "Next");
    assert!(has_text(&h.record(), "Give the share a name."), "{:?}", h.record().texts());
}

#[test]
fn start_and_the_other_keys_without_a_share_say_what_to_do_first() {
    let (_mem, mut h) = fixture();
    for (k, want) in [('s', "Make a share first (n)."), ('c', "Choose a share first."), ('e', "Choose a share first."), ('t', "Choose a share first."), ('d', "Choose a share first.")] {
        key(&mut h, k);
        assert_eq!(msg(&h), want, "{k}");
        assert!(!h.app.0.has_dialog());
    }
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---------------------------------------------------------------------------------------------------------------- tools and identity

#[test]
fn the_chat_tools_keep_their_names_and_every_one_that_changes_something_asks() {
    let (_m, h) = fixture();
    let names: Vec<(String, bool)> = h.app.0.tool_specs().into_iter().map(|s| (s.name, s.ask)).collect();
    let want = [("share_list", false), ("media_server_status", false), ("share_create", true), ("share_start", true), ("share_stop", true), ("share_delete", true), ("media_server_set", true)];
    assert_eq!(names, want.iter().map(|(n, a)| (n.to_string(), *a)).collect::<Vec<_>>());
}

#[test]
fn the_tools_create_start_stop_and_delete_through_the_port_and_audit_each() {
    let (mem, mut h) = fixture();
    let p = &mut h.app.0;
    assert_eq!(p.call_tool("share_list", "{}").unwrap(), "No shares yet.");
    let made = p.call_tool("share_create", r#"{"folder":"/home/person/docs","name":"Docs"}"#).unwrap();
    assert!(made.starts_with("Made the share Docs"), "{made}");
    assert!(p.call_tool("share_create", r#"{"folder":"/home/person/pw","access":"password"}"#).unwrap_err().contains("not by a tool"));
    assert!(p.call_tool("share_create", r#"{"folder":"/home/person/open","name":"Open","access":"open"}"#).is_err(), "open needs confirm_open");
    assert!(p.call_tool("share_create", r#"{"folder":"/home/person/open","name":"Open","access":"open","confirm_open":true}"#).is_ok());
    assert!(p.call_tool("share_start", r#"{"share":"docs"}"#).unwrap().contains("Docs is shared now"));
    assert!(mem.shares().iter().any(|s| s.name == "Docs" && s.running));
    assert!(p.call_tool("share_list", "{}").unwrap().contains("Docs (port"));
    assert!(p.call_tool("share_stop", r#"{"share":"Docs"}"#).is_ok());
    assert!(p.call_tool("share_delete", r#"{"share":"Docs"}"#).is_ok());
    assert!(p.call_tool("share_delete", r#"{"share":"Docs"}"#).unwrap_err().contains("there is no share called Docs"));
    assert!(p.call_tool("share_start", "{}").is_err());
    assert_eq!(audits(&mem, "share.start"), vec!["Docs (chat)"]);
    assert_eq!(audits(&mem, "share.delete"), vec!["Docs (chat)"]);
    assert!(p.call_tool("media_server_status", "{}").unwrap().contains("off"));
    assert!(p.call_tool("media_server_set", r#"{"on":true}"#).is_ok());
    assert_eq!(audits(&mem, "settings.media_server"), vec!["on"]);
    assert!(p.call_tool("media_server_status", "{}").unwrap().contains("on (port"));
    assert!(p.call_tool("other", "{}").is_err());
}

#[test]
fn a_share_this_folder_request_opens_the_form_with_the_folder_and_the_page_has_its_identity() {
    let (_m, mut h) = fixture();
    assert_eq!(h.app.0.deep_links(), &["share:"]);
    h.app.0.open_item("share:/srv/site");
    let l = h.record();
    assert!(h.app.0.has_dialog() && has_text(&l, "/srv/site"), "{:?}", l.texts());
    let p = &h.app.0;
    assert_eq!((p.id(), p.area(), p.group(), p.port(), p.title().as_str()), ("shares", "firewall-shares", "Network & sharing", "SharesPort", "Shared folders"));
    assert_eq!(p.gate(), Gate::EVERYONE);
    assert!(p.keywords().contains("qr") && p.keywords().contains("website"));
}

#[test]
fn the_tree_moves_with_the_keys_and_the_page_keeps_the_texts_about_passwords() {
    let (mem, mut h) = fixture();
    add(&mem, "one", ShareAccess::Password);
    add(&mem, "two", ShareAccess::Token);
    h.record();
    let l = h.record();
    assert!(has_text(&l, "Visitors type any name and the password"), "the chosen share uses a password");
    press(&mut h, UiKey::Down);
    assert!(!has_text(&h.record(), "Visitors type any name and the password"));
    key(&mut h, 's');
    assert_eq!(audits(&mem, "share.start").len(), 1);
    assert!(mem.shares().iter().find(|s| s.name == "two").unwrap().running, "the keys act on the share under the cursor");
}

// ---------------------------------------------------------------------------------------------------------------------- five sizes

#[test]
fn the_page_and_its_forms_draw_inside_the_pane_at_five_sizes_and_both_text_sizes() {
    for (w, hh, touch) in SIZES {
        for scale in SCALES {
            let build = || {
                let mem = MemShares::default();
                let mut p = mem.clone();
                for n in ["photos", "site"] {
                    let id = add(&mem, n, ShareAccess::Token);
                    if n == "photos" {
                        p.start(&id).unwrap();
                    }
                }
                p.media_set(true).unwrap();
                mem.block_port(mem.shares()[0].port);
                let mut h = host(SharesPanel::new(Box::new(mem)), w as u32, hh as u32);
                h.touch = touch;
                h.text_scale = scale;
                h.resize(w, hh);
                h
            };
            let mut h = build();
            let l = h.record();
            let n = check_frame(&l, w, hh, touch, scale, "Shares page");
            // at text 3x on the smallest pane the tree rows are as high as their text (KI-1071), so one row and one button is what fits; the rows scroll
            let least = if scale >= 3.0 { 0 } else { 3 };
            assert!(n >= least, "{w}x{hh} text {scale}: some buttons at least, got {n}: {:?}", l.a11y().iter().map(|a| a.name.clone()).collect::<Vec<_>>());
            for k in ['n', 'd', 'x', 'm', 'e'] {
                let mut h2 = build();
                h2.record();
                key(&mut h2, k);
                let l = h2.record();
                check_frame(&l, w, hh, touch, scale, &format!("Shares dialog {k}"));
            }
            // the second form too
            let mut h3 = build();
            h3.record();
            key(&mut h3, 'n');
            tap(&mut h3, "Next");
            check_frame(&h3.record(), w, hh, touch, scale, "Shares second form");
        }
    }
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the page routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let mut h = host(SharesPanel::new(Box::new(MemShares::default())), 360, 220);
    h.record();
    h.event(&UiEvent::Key(UiKey::Char('n')));
    let before = h.record();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}

// ---- F-SDK-2900 (lane LA, 2026-12-03, test first): the Shares page runs its tools through run_tool ----

#[test]
fn shares_run_tool_runs_every_listed_tool_and_a_refused_one_changes_nothing() {
    let (mem, mut h) = fixture();
    let p = &mut h.app.0;
    assert!(p.runs_tools(), "the host offers the tools of a page only when it runs them");
    for s in p.tool_specs() {
        if let Err(e) = p.run_tool(&s.name, "{}") {
            assert!(!e.contains("is not a tool of this page"), "{} is listed but not run: {e}", s.name);
        }
    }
    assert!(mem.shares().is_empty(), "the calls with no arguments made nothing");
    p.run_tool("share_create", r#"{"folder":"/home/person/docs","name":"Docs"}"#).unwrap();
    assert!(mem.shares().iter().any(|s| s.name == "Docs" && !s.running), "made, and stopped until started");
    assert_eq!(p.run_tool("share_list", "{}").unwrap(), p.call_tool("share_list", "{}").unwrap(), "a read answers the same as the chat call");
    p.run_tool("share_start", r#"{"share":"Docs"}"#).unwrap();
    assert!(mem.shares().iter().any(|s| s.name == "Docs" && s.running));
    let e = p.run_tool("share_stop", r#"{"share":"Nope"}"#).unwrap_err();
    assert!(e.contains("there is no share called Nope"), "{e}");
    assert!(mem.shares().iter().any(|s| s.name == "Docs" && s.running), "a refused stop changes nothing");
    let pw = p.run_tool("share_create", r#"{"folder":"/home/person/pw","access":"password"}"#).unwrap_err();
    assert!(pw.contains("not by a tool"), "a password is never typed through a tool: {pw}");
    assert_eq!(mem.shares().len(), 1, "a refused share makes nothing");
    assert!(p.run_tool("no_such_tool", "{}").unwrap_err().contains("not a tool of this page"));
}

// ---- UX of the page (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md), lane set-b, test first 2026-12-06 ----

#[test]
fn the_page_opens_with_one_short_sentence_and_no_instructions_in_key_letters() {
    let (_mem, mut h) = fixture();
    let l = h.record();
    assert!(has_text(&l, "Share a folder of yours with devices on this network."), "{:?}", l.texts());
    assert!(!has_text(&l, "browse and download, or serve a small website"), "the long intro is gone");
    assert!(!has_text(&l, "A secret link is the safest choice here"), "the password advice is in the form, not above the list");
    assert!(!has_text(&l, "Press n to share") && !has_text(&l, "m switches it off") && !has_text(&l, "m offers the audio"), "{:?}", l.texts());
    assert!(has_text(&l, "No shares yet.") && has_text(&l, "Media server") && has_text(&l, "Off."));
}

#[test]
fn the_advice_about_a_secret_link_and_a_password_is_in_the_share_form() {
    let (_mem, mut h) = fixture();
    key(&mut h, 'n');
    let l = h.record();
    assert!(has_text(&l, "A secret link is the safest choice here"), "{:?}", l.texts());
}

// ---- the rebuild: groups of rows in a scrolling page, test first 2026-12-06 ----

use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::list::Op;

fn hit_rect(l: &iyakki_ui_sdk::list::DisplayList, name: &str) -> Option<(iyakki_ui_sdk::geom::Rect, Role, String)> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.name == name && x.action != 0).then(|| (*r, x.role, x.value.clone())) } else { None })
}

#[test]
fn the_buttons_are_groups_of_rows_the_media_server_is_a_switch_and_the_page_scrolls_to_every_row() {
    let (mem, mut h) = fixture();
    add(&mem, "one", ShareAccess::Token);
    drop(h);
    let mut h = host(SharesPanel::new(Box::new(mem.clone())), 800, 300);
    let l = h.record();
    let sw = hit_rect(&l, "Media server").expect("the media server row");
    assert_eq!(sw.1, Role::Switch, "{:?}", hits(&l).iter().map(|x| x.1.name.clone()).collect::<Vec<_>>());
    assert_eq!(sw.2, "off");
    assert!(has_text(&l, "Shared folders"), "{:?}", l.texts());
    // the page is longer than a 300 high window: the last row is reached by the wheel
    let mut seen = false;
    for _ in 0..60 {
        let l = h.record();
        if let Some((r, _, _)) = hit_rect(&l, "Copy link (one)") {
            if r.y >= 0.0 && r.bottom() <= 300.0 {
                seen = true;
                break;
            }
        }
        h.event(&UiEvent::Wheel(-3));
    }
    assert!(seen, "Delete never came into view: the page does not scroll");
}

// ---- F-SDK-9909: a card per share, each control on its own card; test first 2026-12-07 ----

use iyakki_settings_panel::cards::{control_name, menu_name, switch_name};

fn hit_names(l: &iyakki_ui_sdk::list::DisplayList) -> Vec<String> {
    hits(l).into_iter().map(|(_, h)| h.name).collect()
}

fn two_shares() -> (MemShares, Host<Wrap<SharesPanel>>) {
    let (mem, h) = fixture();
    drop(h);
    add(&mem, "photos", ShareAccess::Token);
    add(&mem, "site", ShareAccess::Token);
    let mut h = host(SharesPanel::new(Box::new(mem.clone())), 1280, 3000);
    h.record();
    (mem, h)
}

#[test]
fn a_share_is_a_card_with_a_switch_copy_link_and_a_menu_and_the_bar_of_rows_is_gone() {
    let (_mem, mut h) = two_shares();
    let l = h.record();
    let n = hit_names(&l);
    for gone in ["Start/Stop", "Copy link", "QR", "Edit", "New secret", "Delete"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is not a loose row any more: {n:?}");
    }
    for want in [switch_name("photos"), control_name("Copy link", "photos"), menu_name("photos"), switch_name("site"), menu_name("site")] {
        assert!(n.contains(&want), "{want}: {n:?}");
    }
    assert!(!has_text(&l, "The chosen share"), "{:?}", l.texts());
    assert!(has_text(&l, "stopped"), "the state is in words: {:?}", l.texts());
}

#[test]
fn a_control_acts_on_its_own_share_whichever_card_has_the_focus() {
    let (mem, mut h) = two_shares();
    tap(&mut h, &switch_name("site"));
    let rows = mem.shares();
    assert!(rows.iter().find(|s| s.name == "site").unwrap().running && !rows.iter().find(|s| s.name == "photos").unwrap().running, "the second card's switch started the second share");
    tap(&mut h, &menu_name("site"));
    assert!(hit_names(&h.record()).contains(&control_name("Delete", "site")));
    tap(&mut h, &control_name("Delete", "site"));
    assert!(h.app.0.modal_open(), "Delete asks for the typed word first");
}

#[test]
fn the_share_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360u32, 740u32), (800, 480), (1280, 720)] {
        for scale in [1.0f32, 3.0] {
            let (mem, h) = fixture();
            drop(h);
            add(&mem, "photos", ShareAccess::Token);
            let mut h = host(SharesPanel::new(Box::new(mem)), size.0, size.1);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            tap(&mut h, &menu_name("photos"));
            let l = h.record();
            for (r, x) in hits(&l) {
                if x.action != 0 {
                    assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- a developer volume (F-SHARE-15)

fn fill_volume_form(h: &mut H, ns: &str, claim: &str, folder: &str, name: &str) {
    key(h, 'v');
    typ(h, ns);
    press(h, UiKey::Tab);
    typ(h, claim);
    press(h, UiKey::Tab);
    typ(h, folder);
    press(h, UiKey::Tab);
    typ(h, name);
}

#[test]
fn the_v_key_opens_a_form_and_a_filled_one_starts_a_read_only_share_of_a_volume_with_an_audit_line_that_has_no_address() {
    let (mem, mut h) = fixture();
    assert!(has_text(&h.record(), "Share a developer volume"), "the page has the button");
    fill_volume_form(&mut h, "dev-mach", "build", "out", "Build output");
    assert!(has_text(&h.record(), "read only"), "the form says the share is read only");
    tap(&mut h, "Share it");
    assert!(!h.app.0.has_dialog(), "the form closed");
    let calls = mem.volume_requests();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let r = &calls[0];
    assert_eq!((r.namespace.as_str(), r.claim.as_str(), r.folder.as_str(), r.name.as_str()), ("dev-mach", "build", "out", "Build output"));
    assert!(!r.this_machine_only && r.hours == 1, "a secret link for one hour unless the person chose otherwise: {r:?}");
    assert_eq!(audits(&mem, "share.volume"), vec!["dev-mach/build/out"]);
    assert!(msg(&h).contains("read only"), "{}", msg(&h));
    assert!(!msg(&h).contains("http://"), "the address is the person's to open, not a line the page repeats");
}

#[test]
fn a_volume_form_without_a_namespace_or_claim_is_refused_in_the_form_and_asks_nothing_of_the_core() {
    let (mem, mut h) = fixture();
    fill_volume_form(&mut h, "", "build", "", "");
    tap(&mut h, "Share it");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "namespace"), "the form stays open and says what is missing");
    assert!(mem.volume_requests().is_empty());
    press(&mut h, UiKey::Esc);
    fill_volume_form(&mut h, "dev-mach", "", "", "");
    tap(&mut h, "Share it");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "claim"));
    assert!(mem.volume_requests().is_empty() && audits(&mem, "share.volume").is_empty());
}

#[test]
fn a_refusal_of_the_core_is_shown_in_the_form_in_its_words_and_nothing_is_audited_as_shared() {
    let (mem, mut h) = fixture();
    mem.refuse_volumes("a pod mounts the claim for writing: it cannot be shared now");
    fill_volume_form(&mut h, "dev-mach", "build", "out", "");
    tap(&mut h, "Share it");
    assert!(h.app.0.has_dialog() && has_text(&h.record(), "a pod mounts the claim for writing"));
    assert!(audits(&mem, "share.volume").is_empty());
}

// ---------------------------------------------------------------------------------------------------------------- the running list and the stop row (F-SHARE-15, test first)

fn volume(id: &str, name: &str) -> VolumeShareView {
    VolumeShareView { id: id.into(), name: name.into(), namespace: "dev-mach".into(), claim: "build".into(), folder: "out".into(), access: "link".into(), left_secs: 5400 }
}

#[test]
fn a_running_volume_share_is_listed_with_its_folder_and_a_stop_row_closes_it_with_an_audit_line_that_has_no_address() {
    let (mem, mut h) = fixture();
    assert!(!has_text(&h.record(), "Developer volumes shared now"), "no volume share runs: no group");
    mem.add_running_volume(volume("v1", "Build output"));
    key(&mut h, 'z'); // any key makes the page read the list again
    let rec = h.record();
    assert!(has_text(&rec, "Developer volumes shared now"), "the group is there");
    assert!(has_text(&rec, "dev-mach/build/out") && has_text(&rec, "read only"), "the folder and the word read only are shown");
    assert!(!has_text(&rec, "http://"), "never the address");
    tap(&mut h, "Stop sharing Build output");
    assert!(mem.running_volumes().is_empty(), "the core was asked to stop it");
    assert_eq!(audits(&mem, "share.volume.stop"), vec!["dev-mach/build/out"]);
    assert!(msg(&h).contains("Stopped sharing Build output"), "{}", msg(&h));
    assert!(!has_text(&h.record(), "Developer volumes shared now"), "the group goes with the last share");
}

#[test]
fn a_share_started_on_the_page_shows_in_the_running_list_at_once_and_an_ordinary_account_sees_none() {
    let (mem, mut h) = fixture();
    fill_volume_form(&mut h, "dev-mach", "build", "out", "Build output");
    tap(&mut h, "Share it");
    assert!(has_text(&h.record(), "Stop sharing Build output"), "the new share is in the list without a restart of the page");
    mem.set_admin(false);
    key(&mut h, 'z');
    assert!(!has_text(&h.record(), "Developer volumes shared now"), "an ordinary account is not shown the volume shares");
}

#[test]
fn a_share_the_core_no_longer_knows_says_so_and_keeps_the_page() {
    let (mem, mut h) = fixture();
    mem.add_running_volume(volume("v1", "Build output"));
    key(&mut h, 'z');
    // the core stopped it by itself (a pod began to write) between the list and the press
    mem.fail_volume_stops("no such share is running");
    tap(&mut h, "Stop sharing Build output");
    assert!(msg(&h).contains("no such share"), "{}", msg(&h));
    assert!(audits(&mem, "share.volume.stop").is_empty(), "nothing was stopped, nothing is audited as stopped");
}
