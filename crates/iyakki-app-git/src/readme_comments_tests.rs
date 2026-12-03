//! F-SDK-7484 (lane X2): the README of a repository drawn as Markdown (headings, bullets, bold and code, with no marker left on the screen), and the comments of an
//! issue or a pull request read through the port. Over the in-memory port. How to remove: delete this file and its `mod` line in `more_tests.rs`, `TextPage::md`,
//! `TextPage::comments` and the port method `repo_issue_comments`.

use iyakki_ui_sdk::git::{CommentRow, FileView, IssueRow};

use super::*;

#[test]
fn a_readme_is_drawn_as_markdown_with_no_marker_on_the_screen_and_a_source_file_stays_plain_mono_lines() {
    let mem = demo_hosts();
    mem.set_file("gh", "team/website", "README.md", FileView::Text(vec!["# Website".into(), "".into(), "The public **site** of the team.".into(), "- first step".into(), "- second `step`".into()]));
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "README");
    assert_eq!(h.app.screen(), Screen::Text);
    let l = h.record();
    assert!(has_text(&l, "Website") && has_text(&l, "first") && has_text(&l, "second") && has_text(&l, "site"), "{:?}", l.texts());
    assert!(!has_text(&l, "# Website") && !has_text(&l, "**site**") && !has_text(&l, "`step`"), "a Markdown marker is on the screen: {:?}", l.texts());
    // the page as plain lines (what a tool reads) is still the file as written
    assert_eq!(h.app.text_lines()[0], "# Website");
    // a file that is not a README is not read as Markdown
    press(&mut h, UiKey::Esc);
    mem.set_file("gh", "team/website", "src/main.rs", FileView::Text(vec!["# not a heading".into(), "fn main() {}".into()]));
    tap(&mut h, "src/");
    tap(&mut h, "main.rs");
    assert!(has_text(&h.record(), "# not a heading"), "{:?}", h.record().texts());
}

#[test]
fn the_comments_of_an_issue_are_read_through_the_port_and_shown_under_its_body_oldest_first() {
    let mem = demo_hosts();
    mem.set_comments("gh", "team/website", 7, vec![CommentRow { author: "Bob".into(), when: 1_791_000_100, body: "Fixed in the next build.\nThanks for the report.".into() }, CommentRow { author: "Amy".into(), when: 1_791_000_200, body: "Confirmed.".into() }]);
    let mut h = host(&mem);
    open_repo(&mut h);
    key(&mut h, '4');
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Text);
    let lines = h.app.text_lines();
    assert!(lines.contains(&"Details of The header jumps.".to_string()), "{lines:?}");
    let at = lines.iter().position(|l| l == "Comments (2)").unwrap_or_else(|| panic!("no comments heading: {lines:?}"));
    let after = lines[at..].join("\n");
    assert!(after.find("Bob").unwrap() < after.find("Amy").unwrap(), "oldest first: {after}");
    assert!(after.contains("Fixed in the next build.") && after.contains("Thanks for the report.") && after.contains("Confirmed."), "{after}");
    assert!(mem.asked().contains(&"comments gh team/website #7".to_string()), "{:?}", mem.asked());
    assert!(has_text(&h.record(), "Fixed in the next build."), "{:?}", h.record().texts());
}

#[test]
fn an_issue_with_no_comments_is_not_asked_about_any() {
    let mem = demo_hosts();
    mem.set_issues("gh", "team/website", false, vec![IssueRow { number: 5, title: "Quiet".into(), state: "open".into(), author: "Amy".into(), when: 1_791_000_000, labels: vec![], body: "Nothing yet.".into(), pr: false, comments: 0 }]);
    let mut h = host(&mem);
    open_repo(&mut h);
    key(&mut h, '4');
    press(&mut h, UiKey::Enter);
    assert!(!mem.asked().iter().any(|a| a.starts_with("comments")), "{:?}", mem.asked());
    assert!(!h.app.text_lines().iter().any(|l| l.starts_with("Comments")));
}
