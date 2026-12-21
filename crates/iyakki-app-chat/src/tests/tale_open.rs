//! Lane talesui (tests first): the Tales Change button asks the shell to open the Chat on `tale:<id>`: the box starts with "Change the story: " and has the
//! keyboard, the chat is told which story and which Tales tools to use, and nothing is sent by opening.

use super::*;

#[test]
fn a_tale_item_starts_the_message_change_the_story_with_the_keyboard_in_the_box_and_sends_nothing() {
    let d = MemChatDesk::new();
    let mut h = host_over(d.clone(), 800, 480);
    h.app.open_item("tale:the-brave-teapot");
    assert_eq!(h.app.chat.input, "Change the story: ");
    assert!(h.app.chat.focused && h.app.wants_keyboard());
    assert!(d.assistant_handle().borrow().seen.is_empty(), "opening sends nothing");
    assert!(d.assistant_handle().borrow().context_given().iter().any(|i| i.text.contains("the-brave-teapot") && i.text.contains("tales_story_text") && i.text.contains("tales_revise")), "the chat is told the story");
}

#[test]
fn a_damaged_tale_item_changes_nothing() {
    for bad in ["tale:", "tale:a;b", "tale:x\ny"] {
        let mut h = host_over(MemChatDesk::new(), 800, 480);
        h.app.open_item(bad);
        assert!(h.app.chat.input.is_empty(), "{bad}");
    }
}
