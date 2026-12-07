//! The Copilot cloud results in the Git app (F-SDK-5950): a pull request the cloud agent opened on the person's private mirror is listed on the clone's More page,
//! its diff is shown read-only with a label that says where it comes from, and "Apply to my branch" is a separate yes that goes onto a new local branch.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::git::CopilotItem;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn host(mem: &MemGit) -> Host<GitApp> {
    Host::new(GitApp::new(Box::new(mem.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn press(h: &mut Host<GitApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn tap(h: &mut Host<GitApp>, part: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains(part).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named like {part}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn open_website(h: &mut Host<GitApp>) {
    press(h, UiKey::Down);
    press(h, UiKey::Down);
    press(h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("website"));
}

const DIFF: &str = "diff --git a/src/new.txt b/src/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/src/new.txt\n@@ -0,0 +1 @@\n+from copilot\n";

fn with_result() -> (MemGit, iyakki_ui_sdk::host::Host<GitApp>) {
    let mem = MemGit::demo();
    mem.add_copilot(CopilotItem { task: "cc-7".into(), number: 7, title: "Add the thing".into(), additions: 1, deletions: 0, ci: "passing".into() }, DIFF);
    let mut h = host(&mem);
    open_website(&mut h);
    (mem, h)
}

#[test]
fn the_more_page_lists_a_copilot_result_and_only_when_there_is_one() {
    let (_m, mut h) = with_result();
    tap(&mut h, "More");
    let l = h.record();
    assert!(has_text(&l, "Copilot, mirror PR #7: Add the thing"), "{:?}", l.texts());
    let plain = MemGit::demo();
    let mut h2 = host(&plain);
    open_website(&mut h2);
    tap(&mut h2, "More");
    assert!(!has_text(&h2.record(), "Copilot, mirror PR"));
}

#[test]
fn the_diff_is_labelled_where_it_comes_from_and_has_an_apply_button_that_other_diffs_lack() {
    let (mem, mut h) = with_result();
    tap(&mut h, "More");
    let more = h.record();
    assert!(has_text(&more, "Copilot, mirror PR #7"));
    h.app.open_copilot("cc-7");
    let l = h.record();
    assert_eq!(h.app.diff_title(), "From Copilot, mirror PR #7: Add the thing");
    assert!(has_text(&l, "from copilot"), "{:?}", l.texts());
    assert!(h.record().a11y().iter().any(|n| n.name == "Apply to my branch"));
    assert!(mem.asked().iter().any(|a| a == "copilot-diff cc-7"));
    assert!(!mem.asked().iter().any(|a| a.starts_with("copilot-apply")), "showing the diff applies nothing");
}

#[test]
fn apply_is_a_separate_yes_and_a_no_applies_nothing() {
    let (mem, mut h) = with_result();
    h.app.open_copilot("cc-7");
    tap(&mut h, "Apply to my branch");
    assert!(h.app.asking());
    let l = h.record();
    for t in ["From Copilot, mirror PR #7", "new local branch copilot/pr-7", "nothing is pushed"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(!mem.asked().iter().any(|a| a.starts_with("copilot-apply")), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert!(!mem.asked().iter().any(|a| a.starts_with("copilot-apply")), "a no applies nothing");
    tap(&mut h, "Apply to my branch");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().iter().any(|a| a.starts_with("copilot-apply ") && a.ends_with(" cc-7")), "{:?}", mem.asked());
    assert!(h.app.status().is_some_and(|s| s.0.contains("copilot/pr-7") && s.0.contains("nothing was pushed")), "{:?}", h.app.status());
}

#[test]
fn the_chat_tools_list_the_results_and_apply_only_by_the_one_that_asks() {
    let (mem, mut h) = with_result();
    let specs = crate::chat_tools::tool_specs();
    let read = specs.iter().find(|t| t.name == "git_copilot_results").expect("read tool");
    let apply = specs.iter().find(|t| t.name == "git_copilot_apply").expect("apply tool");
    assert!(!read.ask && apply.ask);
    let said = h.app.run_tool("git_copilot_results", "{}").unwrap();
    assert!(said.contains("#7") && said.contains("Add the thing") && said.contains("+1 -0") && said.contains("cc-7"), "{said}");
    assert!(!mem.asked().iter().any(|a| a.starts_with("copilot-apply")));
    let done = h.app.run_tool("git_copilot_apply", r#"{"repo":"website","task":"cc-7"}"#).unwrap();
    assert!(done.contains("copilot/pr-7"), "{done}");
    assert!(h.app.run_tool("git_copilot_apply", r#"{"repo":"website","task":"nope"}"#).is_err());
}
