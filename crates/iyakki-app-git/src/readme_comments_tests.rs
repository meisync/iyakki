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

// ---- F-SDK-9975 (test first): a picture inside a README

fn logo(w: u32, h: u32) -> iyakki_ui_sdk::canvas::Image {
    iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: w, height: h, seq: 7, data: std::sync::Arc::new(vec![180; (w * h * 4) as usize]) }
}

fn pictures(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count()
}

fn readme_with_picture(mem: &MemGit) {
    mem.set_file("gh", "team/website", "README.md", FileView::Text(vec!["# Website".into(), "".into(), "![The site logo](docs/logo.png)".into(), "".into(), "Below the picture.".into()]));
}

#[test]
fn a_picture_inside_a_readme_is_drawn_when_the_port_hands_it_over_and_asked_for_once_with_the_readmes_own_place() {
    let mem = demo_hosts();
    readme_with_picture(&mem);
    mem.set_readme_picture("gh", "team/website", "docs/logo.png", logo(120, 60));
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "README");
    let l = h.record();
    assert_eq!(pictures(&l), 1, "{:?}", l.texts());
    assert!(has_text(&l, "logo") && has_text(&l, "Below"), "the words of the picture stay as its caption: {:?}", l.texts());
    h.record();
    h.record();
    let asked: Vec<String> = mem.asked().into_iter().filter(|a| a.starts_with("picture")).collect();
    assert_eq!(asked, ["picture gh team/website README.md docs/logo.png"], "asked once, not on every frame");
    assert_eq!(h.app.text_lines()[2], "![The site logo](docs/logo.png)", "the lines a tool reads are the file as written");
}

#[test]
fn a_readme_whose_picture_the_port_does_not_give_keeps_the_words_and_draws_no_picture() {
    let mem = demo_hosts();
    readme_with_picture(&mem);
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "README");
    let l = h.record();
    assert_eq!(pictures(&l), 0);
    assert!(has_text(&l, "logo"), "{:?}", l.texts());
}

#[test]
fn only_the_first_eight_pictures_of_a_readme_are_asked_for() {
    let mem = demo_hosts();
    let lines: Vec<String> = (0..12).flat_map(|i| [format!("![pic {i}](img/{i}.png)"), String::new()]).collect();
    mem.set_file("gh", "team/website", "README.md", FileView::Text(lines));
    for i in 0..12 {
        mem.set_readme_picture("gh", "team/website", &format!("img/{i}.png"), logo(10, 10));
    }
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "README");
    h.record();
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("picture")).count(), 8, "{:?}", mem.asked());
}

#[test]
fn the_chat_tool_says_which_pictures_of_the_open_readme_are_drawn_and_only_reads() {
    let mem = demo_hosts();
    mem.set_file("gh", "team/website", "README.md", FileView::Text(vec!["![The site logo](docs/logo.png)".into(), "".into(), "![A diagram](docs/missing.png)".into()]));
    mem.set_readme_picture("gh", "team/website", "docs/logo.png", logo(40, 20));
    let spec = crate::chat_tools::tool_specs().into_iter().find(|s| s.name == "git_readme_pictures").expect("the tool");
    assert!(!spec.ask, "it only reads what is already on the page");
    let mut h = host(&mem);
    assert_eq!(h.app.run_tool("git_readme_pictures", "{}").unwrap_err(), "No README is open.");
    open_repo(&mut h);
    tap(&mut h, "README");
    let said = h.app.run_tool("git_readme_pictures", "{}").unwrap();
    assert_eq!(said, "2 pictures: The site logo (docs/logo.png) is drawn; A diagram (docs/missing.png) is not available, its words are shown.");
}

// ---- F-SDK-9975b (test first): a README picture at a web address, asked of the port only after the person's yes, and never waited for

fn readme_with_web_picture(mem: &MemGit) {
    mem.set_file("gh", "team/website", "README.md", FileView::Text(vec!["# Website".into(), "".into(), "![Build badge](https://img.example.org/badge.png)".into(), "".into(), "![Local logo](docs/logo.png)".into()]));
    mem.set_readme_picture("gh", "team/website", "docs/logo.png", logo(20, 10));
    mem.set_readme_picture_late("gh", "team/website", "https://img.example.org/badge.png", logo(30, 8));
}

#[test]
fn a_web_picture_of_a_readme_is_not_asked_for_before_the_yes_and_arrives_later_without_holding_the_page() {
    let mem = demo_hosts();
    readme_with_web_picture(&mem);
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "README");
    let l = h.record();
    assert_eq!(pictures(&l), 1, "only the picture of the repository is drawn: {:?}", l.texts());
    assert!(!mem.asked().iter().any(|a| a.contains("img.example.org")), "no web address reaches the port before the yes: {:?}", mem.asked());
    assert!(names(&l).iter().any(|n| n == "Show web pictures"), "{:?}", names(&l));
    // a No fetches nothing
    tap(&mut h, "Show web pictures");
    assert!(h.app.question().is_some_and(|q| q.contains("web pictures")));
    tap(&mut h, "Cancel");
    h.record();
    assert!(!mem.asked().iter().any(|a| a.contains("img.example.org")));
    // the yes: the port is asked, says it is busy, the page keeps working, and the picture appears on a later beat
    tap(&mut h, "Show web pictures");
    tap(&mut h, "Show the pictures");
    assert_eq!(h.app.screen(), Screen::Text, "the page is still open and answering");
    assert_eq!(pictures(&h.record()), 1, "the fetch has not ended yet");
    wait(&mut h, 4);
    assert_eq!(pictures(&h.record()), 2, "the web picture is drawn once it has arrived");
    let asks = mem.asked().iter().filter(|a| a.contains("img.example.org")).count();
    wait(&mut h, 4);
    assert_eq!(mem.asked().iter().filter(|a| a.contains("img.example.org")).count(), asks, "no more asking once it is there");
    assert!(!names(&h.record()).iter().any(|n| n == "Show web pictures"), "nothing waits for a yes any more");
}

#[test]
fn the_chat_tool_for_web_pictures_asks_first_and_says_when_none_wait() {
    let mem = demo_hosts();
    readme_with_web_picture(&mem);
    let spec = crate::chat_tools::tool_specs().into_iter().find(|s| s.name == "git_readme_web_pictures").expect("the tool");
    assert!(spec.ask, "a fetch from the web leaves this computer: the person approves");
    let mut h = host(&mem);
    assert_eq!(h.app.run_tool("git_readme_web_pictures", "{}").unwrap_err(), "No README is open.");
    open_repo(&mut h);
    tap(&mut h, "README");
    h.record();
    h.app.run_tool("git_readme_web_pictures", "{}").unwrap();
    wait(&mut h, 4);
    assert_eq!(pictures(&h.record()), 2);
    assert_eq!(h.app.run_tool("git_readme_web_pictures", "{}").unwrap(), "No picture of this README is waiting at a web address.");
}

// ---- F-SDK-7484 (lane git3, test first): a rich README at three sizes, a link copied, a code block copied, the links told by a tool

fn rich_readme(mem: &MemGit) {
    let lines = [
        "# Website",
        "",
        "The **public** site of the *team*, built with `make site`.",
        "",
        "![The site logo](docs/logo.png)",
        "",
        "## Steps",
        "- first step",
        "- second step with [the guide](https://example.org/guide)",
        "1. one",
        "2. two",
        "",
        "> A quote from the maintainers.",
        "",
        "```",
        "make site",
        "```",
        "",
        "| Name | Role |",
        "|---|---|",
        "| ada | lead |",
        "| bob | docs |",
    ];
    mem.set_file("gh", "team/website", "README.md", FileView::Text(lines.iter().map(|s| s.to_string()).collect()));
    mem.set_readme_picture("gh", "team/website", "docs/logo.png", logo(120, 60));
}

#[test]
fn a_rich_readme_is_drawn_at_three_sizes_with_its_picture_and_no_marker_left() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = demo_hosts();
        rich_readme(&mem);
        let mut h = host_look(&mem, Look::default(), w, hh);
        open_repo(&mut h);
        h.app.open_readme();
        let l = h.record();
        let first = l.clone();
        assert_eq!(h.app.screen(), Screen::Text, "{name}");
        let mut said = l.texts().join(" ");
        assert_eq!(pictures(&l), 1, "{name}: the logo is drawn inline: {:?}", l.texts());
        // the page is longer than the small panes: page down and gather what each view shows
        let mut markers: Vec<String> = l.texts().into_iter().map(String::from).collect();
        for _ in 0..8 {
            press(&mut h, UiKey::PageDown);
            let more = h.record();
            said.push(' ');
            said.push_str(&more.texts().join(" "));
            markers.extend(more.texts().into_iter().map(String::from));
        }
        for want in ["Website", "public", "Steps", "first step", "the guide", "A quote", "make site", "Name", "ada"] {
            assert!(said.contains(want), "{name}: {want} missing: {said}");
        }
        for marker in ["**", "```", ">", "|", "|---|", "![", "#", "##", "-"] {
            assert!(!markers.iter().any(|t| t == marker), "{name}: marker {marker} on the screen: {said}");
        }
        crate::tests::golden(&dir, "readme-rich", name, &first.to_text());
    }
}

#[test]
fn a_tap_on_a_readme_link_copies_its_address_and_says_so_and_opens_nothing() {
    let mem = demo_hosts();
    rich_readme(&mem);
    let mut h = host(&mem);
    open_repo(&mut h);
    h.app.open_readme();
    tap(&mut h, "the guide");
    assert_eq!(mem.copied(), ["https://example.org/guide"]);
    assert!(h.app.status().unwrap().0.contains("https://example.org/guide"), "{:?}", h.app.status());
    assert!(h.app.take_request().is_none(), "a link is never opened by the README");
}

#[test]
fn the_copy_button_of_a_readme_code_block_copies_the_code() {
    let mem = demo_hosts();
    rich_readme(&mem);
    let mut h = host(&mem);
    open_repo(&mut h);
    h.app.open_readme();
    tap(&mut h, "Copy");
    assert_eq!(mem.copied(), ["make site"]);
}

#[test]
fn the_chat_tool_lists_the_links_of_the_open_readme_and_only_reads() {
    let mem = demo_hosts();
    rich_readme(&mem);
    let spec = crate::chat_tools::tool_specs().into_iter().find(|s| s.name == "git_readme_links").expect("the tool");
    assert!(!spec.ask);
    let mut h = host(&mem);
    assert_eq!(h.app.run_tool("git_readme_links", "{}").unwrap_err(), "No README is open.");
    open_repo(&mut h);
    h.app.open_readme();
    h.record();
    let r = h.app.run_tool("git_readme_links", "{}").unwrap();
    assert!(r.contains("the guide") && r.contains("https://example.org/guide") && !r.contains("logo.png"), "{r}");
}
