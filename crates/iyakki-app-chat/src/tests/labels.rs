//! F-SDK-8902 (lane C3, 2026-12-02): the person's own folders and tags on their chats, the third grouping of the list of chats (`Group: folder`), the filter
//! that reads them, and the chat tools that show and set them. Written before the code (TDD-RULE). The core keeps them in the run store
//! (`RunApi::set_labels`, D-1202-9); here the in-memory desk keeps them. HOW TO REMOVE: delete this file and its `mod` line, `RunRow::folder`/`tags`,
//! `ChatDeskPort::set_labels`, the folder grouping of `rebuild_chat_tree`, `chat_earlier_label`.

use super::*;

const NOW: u64 = 10_000_000;

fn desk() -> MemChatDesk {
    let d = MemChatDesk::new();
    d.set_now(NOW);
    d.add_run_at("r1", "completed", "what is the weather", NOW - 3600, 0, &["you: what is the weather", "sunny"]);
    d.add_run_at("r2", "failed", "fix the build error", NOW - 7200, 2, &["you: fix the build error"]);
    d.add_run_at("r3", "completed", "index my notes", NOW - 120, 1, &["you: index my notes"]);
    d.label_run("r2", "Work", &["build", "urgent"]);
    d.label_run("r3", "Work", &[]);
    d
}

fn wide() -> (Host<ChatApp>, MemChatDesk) {
    let d = desk();
    (material_host(&d, 1280, 720), d)
}

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

#[test]
fn the_group_chip_goes_state_then_day_then_folder_and_back() {
    let (mut h, _d) = wide();
    assert!(has(&mut h, "Group: state"));
    tap(&mut h, "Group: state");
    assert!(has(&mut h, "Group: day"));
    tap(&mut h, "Group: day");
    assert!(has(&mut h, "Group: folder"));
    tap(&mut h, "Group: folder");
    assert!(has(&mut h, "Group: state"));
}

#[test]
fn by_folder_the_chats_sit_under_the_folder_with_a_count_and_the_unfiled_ones_are_last() {
    let (mut h, _d) = wide();
    tap(&mut h, "Group: state");
    let l = h.record();
    assert!(hit_of(&l, "Work").is_none(), "not before the third grouping: {:?}", names(&l));
    tap(&mut h, "Group: day");
    let l = h.record();
    let (_, work) = hit_of(&l, "Work").unwrap_or_else(|| panic!("no folder Work: {:?}", names(&l)));
    assert_eq!(work.value, "2", "the count is on the folder row");
    let (_, none) = hit_of(&l, "No folder").expect("the chats without a folder have a group");
    assert_eq!(none.value, "1");
    for chat in ["fix the build error", "index my notes", "what is the weather"] {
        assert!(hit_of(&l, chat).is_some(), "{chat}: {:?}", names(&l));
    }
    let names_now = names(&l);
    let (w, n) = (names_now.iter().position(|x| x == "Work").unwrap(), names_now.iter().position(|x| x == "No folder").unwrap());
    assert!(w < n, "a person's folders come before the unfiled chats");
}

#[test]
fn the_filter_reads_the_folder_and_the_tags() {
    let (mut h, _d) = wide();
    tap(&mut h, "Filter chats");
    type_in(&mut h, "urgent");
    assert!(has(&mut h, "fix the build error") && !has(&mut h, "what is the weather"), "a tag narrows: {:?}", h.record().texts());
    key(&mut h, UiKey::Esc);
    type_in(&mut h, "work");
    assert!(has(&mut h, "index my notes") && has(&mut h, "fix the build error") && !has(&mut h, "what is the weather"), "a folder narrows");
}

#[test]
fn the_tools_show_and_set_the_labels_and_setting_asks() {
    let specs = tool_specs();
    assert_eq!(specs.iter().find(|t| t.name == "chat_earlier_label").map(|t| t.ask), Some(true));
    let (mut h, d) = wide();
    let said = call(&mut h, "chat_earlier_list", "{}").unwrap();
    assert!(said.contains("r2") && said.contains("[Work] #build #urgent"), "{said}");
    assert!(call(&mut h, "chat_earlier_list", r#"{"filter":"urgent"}"#).unwrap().contains("fix the build error"));
    assert_eq!(call(&mut h, "chat_earlier_label", r#"{"id":"r1","folder":"Home","tags":"weather, daily"}"#).unwrap(), "r1 is in Home with the tags weather, daily.");
    assert_eq!(d.labels_of("r1"), ("Home".to_string(), vec!["weather".to_string(), "daily".to_string()]));
    // an empty folder takes it out again
    call(&mut h, "chat_earlier_label", r#"{"id":"r1","folder":"","tags":""}"#).unwrap();
    assert_eq!(d.labels_of("r1"), (String::new(), vec![]));
    assert!(call(&mut h, "chat_earlier_label", r#"{"id":"nope","folder":"X"}"#).unwrap_err().contains("no conversation"));
    // a folder name is a short plain word, never a path
    assert!(call(&mut h, "chat_earlier_label", r#"{"id":"r1","folder":"../etc"}"#).is_err());
}

#[test]
fn a_desk_that_cannot_keep_them_says_so_and_nothing_changes() {
    let (mut h, d) = wide();
    d.refuse_labels(Some("This computer cannot keep folders."));
    assert_eq!(call(&mut h, "chat_earlier_label", r#"{"id":"r1","folder":"Home"}"#).unwrap_err(), "This computer cannot keep folders.");
    assert_eq!(d.labels_of("r1"), (String::new(), vec![]));
}
