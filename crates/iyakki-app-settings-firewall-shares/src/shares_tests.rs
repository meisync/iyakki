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
    assert!(has_text(&l, "person  :8082"), "{:?}", l.texts());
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
    assert!(mem.media_status().is_some() && has_text(&h.record(), "Media server: on"));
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
    for (k, want) in [('s', "Make a share first (n)."), ('c', "Choose a share first (Up/Down)."), ('e', "Choose a share first (Up/Down)."), ('t', "Choose a share first (Up/Down)."), ('d', "Choose a share first (Up/Down).")] {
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
    assert!(has_text(&l, "A secret link is the safest choice here"));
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
            let least = if scale >= 3.0 && hh <= 480.0 { 2 } else { 3 };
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
