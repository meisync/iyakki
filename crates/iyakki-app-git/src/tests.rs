//! The behaviour tests of GIT as an SDK app (the clones on this computer, where each stands, the log, the diffs; and the writes stage, unstage and commit, F-SDK-1520). The older tile's
//! tests that belong to this slice (a local clone is read, never a host; the status, the log and the diffs of a clone) are covered here over `MemGit`; the ones
//! about the hosts, the repository table, clone, fetch, pull and push belong to what this app does not do yet (rows F-SDK-947 and F-SDK-1180 to F-SDK-1183).
//! Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the source rules,
//! golden frames at three sizes and Material skins, and the shared scroll harness for the diff and the lists.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host_look(mem: &MemGit, look: Look, w: u32, h: u32) -> Host<GitApp> {
    Host::new(GitApp::new(Box::new(mem.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemGit) -> Host<GitApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn key(h: &mut Host<GitApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<GitApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn typed(h: &mut Host<GitApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn center_of(l: &DisplayList, part: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains(part).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named like {part}: {:?}", names(l)))
}

fn tap(h: &mut Host<GitApp>, part: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, part);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// The demo's clones are `notes`, `tools`, `website` (sorted): open `website`.
fn open_website(h: &mut Host<GitApp>) {
    press(h, UiKey::Down);
    press(h, UiKey::Down);
    press(h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("website"));
}

// ---- the clones and one clone

#[test]
fn the_clones_are_read_at_the_start_sorted_by_name_and_nothing_else_is_asked_yet() {
    let mem = MemGit::demo();
    let h = host(&mem);
    assert_eq!(h.app.clone_names(), ["notes", "tools", "website"]);
    assert_eq!(h.app.screen(), Screen::Clones);
    assert_eq!(mem.asked(), ["clones"], "the state of a clone is read when it is opened, not before");
}

#[test]
fn a_port_that_cannot_read_is_said_in_words_and_the_empty_app_does_not_ask_again() {
    let mem = MemGit::demo();
    mem.fail_next("git is not on this system");
    let mut h = host(&mem);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("git is not on this system"));
    assert!(has_text(&h.record(), "git is not on this system") && has_text(&h.record(), "No repositories on this computer yet."));
    let e = GitApp::empty();
    assert_eq!(e.status().map(|s| s.0.as_str()), Some("The repositories are not available now."));
}

#[test]
fn opening_a_clone_reads_where_it_stands_and_its_log_and_shows_the_changes_first() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    assert_eq!(mem.asked(), ["clones", "working website", "log website 0"]);
    assert_eq!((h.app.screen(), h.app.tab()), (Screen::Clone, Tab::Changes));
    let w = h.app.working().unwrap();
    assert_eq!((w.branch.as_str(), w.ahead, w.behind, w.changes.len()), ("main", 2, 1, 4));
    let l = h.record();
    for t in ["website", "on main", "tracks origin/main", "2 ahead, 1 behind: pull before you push", "src/main.rs", "docs/notes.md"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_text(&l, "M") && has_text(&l, "?"), "the status letters are on the rows");
    assert!(has_text(&l, "https://git.example.org/team/website.git"), "the address of origin is shown");
}

#[test]
fn a_clean_clone_says_so_and_a_clone_without_an_upstream_makes_no_claim_about_it() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("notes"));
    let l = h.record();
    assert!(has_text(&l, "No changes: the working copy matches the last commit."));
    assert!(!has_text(&l, "up to date") && !has_text(&l, "to pull") && !has_text(&l, "to push"));
}

#[test]
fn history_shows_the_commits_and_m_loads_the_older_ones_a_page_at_a_time() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), Tab::History);
    assert_eq!(h.app.commits().len(), LOG_PAGE);
    let l = h.record();
    assert!(has_text(&l, "Change number 0") && has_text(&l, "Older commits"));
    key(&mut h, 'm');
    assert_eq!(h.app.commits().len(), 60);
    assert!(mem.asked().contains(&"log website 50".to_string()));
    assert!(!has_text(&h.record(), "Older commits"), "no button when the log is complete");
    key(&mut h, 'm');
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("log website 50")).count(), 1, "nothing is asked when there is nothing older");
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.tab(), Tab::Changes);
    key(&mut h, '2');
    assert_eq!(h.app.tab(), Tab::History);
}

#[test]
fn a_changed_file_and_a_commit_open_their_diff_and_esc_goes_back_one_level_at_a_time() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    // the changes are in the order git listed them: src/main.rs first
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Diff);
    assert_eq!(h.app.diff_title(), "src/main.rs");
    assert_eq!(h.app.diff_summary(), (1, 2, 1));
    assert!(mem.asked().contains(&"change website src/main.rs".to_string()));
    let l = h.record();
    // the syntax colours cut a line into pieces: read the lines whole
    let page = l.texts().join("");
    assert!(page.contains("+    println!(\"hello, world\");") && page.contains("-    println!(\"hello\");") && has_text(&l, "1 file · +2 -1"), "{page}");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.screen(), Screen::Clone);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Diff);
    assert!(h.app.diff_title().starts_with("abc0000") || h.app.diff_title().contains("Change number 0"), "{}", h.app.diff_title());
    assert!(mem.asked().iter().any(|a| a.starts_with("commit website ")));
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Clones);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "Esc from the list leaves the app");
}

#[test]
fn a_change_with_no_lines_says_so_instead_of_drawing_an_empty_page() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.diff_title(), "src/lib.rs");
    assert!(has_text(&h.record(), "Git shows no lines for this change"));
}

#[test]
fn copy_puts_the_diff_in_the_copy_slot_and_says_so() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Enter);
    tap(&mut h, "Copy diff");
    let copied = mem.copied();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0], h.app.diff_text());
    assert!(copied[0].contains("+    run();") && copied[0].starts_with("diff --git"));
    assert_eq!(h.app.status().map(|s| s.1), Some(true));
}

#[test]
fn a_refusal_while_opening_is_said_and_the_screen_stays_where_it_was() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Esc);
    mem.fail_next("The folder is not readable.");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("The folder is not readable."));
    mem.fail_next("git took too long.");
    key(&mut h, 'r');
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("git took too long."));
}

#[test]
fn the_search_takes_keys_only_after_a_slash_and_esc_gives_them_back() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    assert!(!h.app.wants_keyboard());
    key(&mut h, 'w');
    assert_eq!(h.app.shown().len(), 3, "a printable key is not a search key until `/`");
    key(&mut h, '/');
    assert!(h.app.wants_keyboard());
    typed(&mut h, "web");
    assert_eq!(h.app.shown(), ["website"]);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.shown().len(), 3, "Esc clears the search first");
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.wants_keyboard());
}

#[test]
fn a_tap_opens_a_clone_and_a_wide_pane_keeps_the_list_of_clones_beside_it() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    tap(&mut h, "tools");
    assert_eq!(h.app.open_name(), Some("tools"));
    let l = h.record();
    assert!(has_text(&l, "4 commits to pull") && has_text(&l, "website") && has_text(&l, "notes"), "the list stays at the left: {:?}", l.texts());
    tap(&mut h, "website");
    assert_eq!(h.app.open_name(), Some("website"));
}

#[test]
fn browsing_only_reads_every_ask_of_the_port_while_no_write_was_chosen_is_a_read() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'r');
    key(&mut h, 'm');
    for a in mem.asked() {
        assert!(["clones", "working", "log", "commit", "change"].contains(&a.split(' ').next().unwrap()), "{a}");
    }
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = GitApp::new(Box::new(MemGit::demo()));
    assert_eq!((a.id(), a.title().as_str()), ("git", "Git"));
    assert!(a.hint().contains("Enter open") && a.wants_all_keys() && a.wants_hover() && a.wants_touch());
    assert_eq!(a.help().len(), HELP.len());
}

// ---- touch, sizes, text sizes

fn at_screen(h: &mut Host<GitApp>, screen: &str) {
    match screen {
        "clones" => {}
        "changes" => open_website(h),
        "history" => {
            open_website(h);
            press(h, UiKey::Right);
        }
        "diff" => {
            open_website(h);
            press(h, UiKey::Enter);
        }
        _ => unreachable!(),
    }
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["clones", "changes", "history", "diff"] {
                    let mem = MemGit::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    at_screen(&mut h, screen);
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
    let diff = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../iyakki-ui-sdk/src/diffview.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&diff);
    assert!(bad.is_empty(), "diffview.rs has styling numbers:\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_git_model", "\"/proc", "\"/sys", "\"/dev", "\"/home"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), git and the folders only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"git\"]"));
}

pub(crate) fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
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

fn screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    ["clones", "changes", "history", "diff"]
        .into_iter()
        .map(|s| {
            let mem = MemGit::demo();
            let mut h = host_look(&mem, look.clone(), w, hh);
            at_screen(&mut h, s);
            (s, h.record())
        })
        .collect()
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(Look::default(), w, hh) {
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
        let got = screens(look, 800, 480);
        let classic = screens(Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if *kind == "changes" || *kind == "diff" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): a long diff and long lists on a short pane

fn long_diff(mem: &MemGit) {
    let mut t = String::from("diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,3 +1,200 @@\n keep\n");
    for i in 0..200 {
        t.push_str(&format!("+    let line_{i} = {i}; // a line of the new file that is long enough to need a little room\n"));
    }
    mem.set_change_diff("website", "src/main.rs", &t);
}

#[test]
fn a_long_diff_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemGit::demo();
    long_diff(&mem);
    let mut h = host_look(&mem, Look::default(), 1000, 500);
    open_website(&mut h);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Diff);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the diff", iyakki_ui_sdk::geom::Rect::new(l.width * 0.34, l.height * 0.4, l.width * 0.62, l.height * 0.5)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_log_scrolls_by_wheel_and_trackpad_and_the_list_of_clones_stays_still() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemGit::demo();
    let mut h = host_look(&mem, Look::default(), 1000, 400);
    open_website(&mut h);
    press(&mut h, UiKey::Right);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the log", iyakki_ui_sdk::geom::Rect::new(l.width * 0.45, l.height * 0.5, l.width * 0.5, l.height * 0.4))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the writes (F-SDK-1520): stage, unstage and commit, each planned, shown on a card and run only after a yes

fn asked_runs(mem: &MemGit) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("run ")).collect()
}

fn dialog_words(h: &mut Host<GitApp>) -> String {
    h.record().texts().join(" | ")
}

#[test]
fn a_write_shows_its_card_first_and_only_a_yes_runs_it() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    assert!(!h.app.asking());
    key(&mut h, 's');
    assert_eq!(h.app.question().as_deref(), Some("stage"));
    let t = dialog_words(&mut h);
    assert!(t.contains("Stage 1 file") && t.contains("src/main.rs") && t.contains("Cancel"), "{t}");
    assert!(mem.asked().contains(&"plan stage website".to_string()) && asked_runs(&mem).is_empty(), "looking at the card changes nothing");
    // Esc says no
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Cancelled. Nothing was changed."));
    assert!(asked_runs(&mem).is_empty());
    assert!(!h.app.working().unwrap().changes[0].staged);
    // yes
    key(&mut h, 's');
    press(&mut h, UiKey::Enter);
    assert!(!h.app.asking());
    assert_eq!(asked_runs(&mem), ["run stage website"]);
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("Staged 1 file.", true)));
    let w = h.app.working().unwrap();
    assert!(w.changes[0].staged && !w.changes[0].unstaged, "the list was read again: {:?}", w.changes[0]);
}

#[test]
fn unstage_stage_all_and_a_file_that_cannot_be_staged_again_say_what_they_do_or_why_not() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    // src/main.rs is not staged: u says so in words and opens nothing
    key(&mut h, 'u');
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("src/main.rs is not staged."));
    // the second row, src/lib.rs, is staged: s says so
    press(&mut h, UiKey::Down);
    key(&mut h, 's');
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("src/lib.rs is already staged."));
    key(&mut h, 'u');
    assert!(dialog_words(&mut h).contains("Unstage 1 file"));
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Unstaged 1 file."));
    // all: the card lists every changed file that is not staged yet
    key(&mut h, 'a');
    let t = dialog_words(&mut h);
    assert!(t.contains("Stage 3 files") && t.contains("src/lib.rs") && t.contains("docs/notes.md") && !t.contains("D old.txt") && !t.contains("D  old.txt"), "{t}");
    press(&mut h, UiKey::Enter);
    assert!(h.app.working().unwrap().changes.iter().filter(|c| c.unstaged).count() == 0);
    key(&mut h, 'a');
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Nothing to stage: every change is staged already."));
    // the keys do nothing on History
    press(&mut h, UiKey::Right);
    let runs = asked_runs(&mem).len();
    for c in ['s', 'u', 'a', 'c'] {
        key(&mut h, c);
    }
    assert!(!h.app.asking() && asked_runs(&mem).len() == runs);
}

#[test]
fn a_commit_asks_for_a_message_then_shows_the_files_and_the_message_and_only_then_commits() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'c');
    assert_eq!(h.app.question().as_deref(), Some("Commit message"));
    assert!(h.app.wants_keyboard(), "the form takes the keys");
    // an empty message is not sent on: the form says so and stays
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.question().as_deref(), Some("Commit message"));
    assert!(asked_runs(&mem).is_empty());
    typed(&mut h, "Fix the title");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.question().as_deref(), Some("commit"));
    let t = dialog_words(&mut h);
    assert!(t.contains("Commit 2 files on main") && t.contains("src/lib.rs") && t.contains("old.txt") && t.contains("Message: Fix the title") && t.contains("Nothing is pushed"), "{t}");
    assert!(asked_runs(&mem).is_empty());
    press(&mut h, UiKey::Enter);
    assert_eq!(asked_runs(&mem), ["run commit website"]);
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("Committed def0000 on main.", true)));
    let w = h.app.working().unwrap();
    assert_eq!((w.ahead, w.changes.len()), (3, 2), "the staged files left the list and the commit counts as ahead");
    // the new commit is the first of the log
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "Fix the title"));
}

#[test]
fn a_commit_with_nothing_staged_and_a_cancelled_message_change_nothing() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    // unstage the two staged files, then c has nothing to commit
    press(&mut h, UiKey::Down);
    key(&mut h, 'u');
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    key(&mut h, 'u');
    press(&mut h, UiKey::Enter);
    key(&mut h, 'c');
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Nothing is staged: stage the files to commit first."));
    assert!(!names(&h.record()).contains(&"Commit".to_string()), "no Commit button without staged files: {:?}", names(&h.record()));
    // a message that is started and then turned down
    key(&mut h, 'a');
    press(&mut h, UiKey::Enter);
    key(&mut h, 'c');
    typed(&mut h, "never mind");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert!(asked_runs(&mem).iter().all(|r| !r.contains("commit")));
}

#[test]
fn a_port_that_refuses_the_write_is_said_in_words_and_the_card_is_not_shown() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    mem.fail_next("git is not on this system");
    key(&mut h, 's');
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("git is not on this system", false)));
    // the port fails between the card and the yes: the answer is said, the screen is read again and nothing stays open
    key(&mut h, 's');
    assert!(h.app.asking());
    mem.fail_next("The folder is not writable.");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("The folder is not writable.", false)));
}

#[test]
fn the_buttons_follow_the_row_and_a_tap_opens_the_same_card_as_the_key() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    let n = names(&h.record());
    assert!(n.contains(&"Stage".to_string()) && n.contains(&"Stage all".to_string()) && n.contains(&"Commit".to_string()) && !n.contains(&"Unstage".to_string()), "{n:?}");
    press(&mut h, UiKey::Down);
    let n = names(&h.record());
    assert!(n.contains(&"Unstage".to_string()) && !n.contains(&"Stage".to_string()), "{n:?}");
    tap(&mut h, "Unstage");
    assert_eq!(h.app.question().as_deref(), Some("unstage"));
    // the dialog's own button is tapped (it is drawn on top of the page's)
    let l = h.record();
    let (x, y) = l.ops.iter().rev().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == "Unstage").then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap();
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    assert_eq!(asked_runs(&mem), ["run unstage website"]);
}

#[test]
fn the_cards_and_the_message_form_fit_the_pane_at_every_size_and_text_size_and_on_touch() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for what in ["stage", "commit-form", "commit-card"] {
                    let mem = MemGit::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    open_website(&mut h);
                    match what {
                        "stage" => {
                            key(&mut h, 's');
                        }
                        "commit-form" => {
                            key(&mut h, 'c');
                        }
                        _ => {
                            key(&mut h, 'c');
                            typed(&mut h, "A message");
                            press(&mut h, UiKey::Enter);
                        }
                    }
                    assert!(h.app.asking(), "{what}");
                    for n in h.record().a11y() {
                        assert!(!n.name.is_empty(), "a control has no name in {what} at {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane in {what} at {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                    }
                }
            }
        }
    }
}

#[test]
fn the_cards_are_golden_at_three_sizes_and_on_the_material_skins() {
    use iyakki_ui_sdk::skins::shipped;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemGit::demo();
        let mut h = host_look(&mem, Look::default(), w, hh);
        open_website(&mut h);
        key(&mut h, 'c');
        golden(&dir, "commit-form", name, &h.record().to_text());
        typed(&mut h, "Fix the title");
        press(&mut h, UiKey::Enter);
        golden(&dir, "commit-card", name, &h.record().to_text());
    }
    for key_name in ["material-light", "material-dark"] {
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemGit::demo();
        let mut h = host_look(&mem, look, 800, 480);
        open_website(&mut h);
        key(&mut h, 's');
        golden(&dir, &format!("stage-card-{key_name}"), "800x480", &h.record().to_text());
    }
}

#[test]
fn the_source_runs_a_write_only_in_the_function_that_follows_a_yes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let code = std::fs::read_to_string(dir.join("lib.rs")).unwrap();
    let net = std::fs::read_to_string(dir.join("net.rs")).unwrap();
    let tools = std::fs::read_to_string(dir.join("chat_tools.rs")).unwrap();
    // a write goes through `run_load`: first in `run_op` (after the yes), and again only in `poll_write`, for the very op `run_op` kept
    assert_eq!(code.matches("self.port.run(").count(), 0);
    assert_eq!(code.matches("self.port.run_load(").count(), 2);
    let at = code.find("self.port.run_load(").unwrap();
    assert!(code[..at].rfind("fn run_op").is_some_and(|f| at - f < 400));
    let again = code.rfind("self.port.run_load(").unwrap();
    assert!(code[..again].rfind("fn poll_write").is_some_and(|f| again - f < 400));
    assert_eq!(code.matches("pending_write = Some(").count(), 1, "only run_op keeps an op to ask again");
    assert_eq!(net.matches("self.run_op(").count(), 3, "run_op is called from the dialog's yes only: the plain card, and the two buttons of the card with a sign-off");
    assert_eq!(code.matches("self.run_op(").count(), 0);
    // the assistant's tool calls it only after the host asked the person (every tool that does is declared with ask = true)
    assert_eq!(tools.matches("self.run_op(").count(), 1);
    assert!(tools.contains("fn tool_write"));
    // a job leaves this computer only from the yes of its card (the tool: after the host's approval of an asking tool)
    assert_eq!(net.matches("self.port.start_net(").count(), 1);
    assert_eq!(code.matches("start_net(").count() + tools.matches("self.port.start_net(").count(), 0);
}

// F-SDK-7406 / KI-3904: a clone whose upstream branch is not known here never says "up to date" (the owner rule: never fail silently).
// To remove: delete this test and the `upstream_gone` arm in `lib.rs`.
#[test]
fn a_clone_whose_upstream_is_not_known_here_never_says_up_to_date_and_says_what_to_do() {
    let mem = MemGit::new();
    mem.add_clone("deep", "https://git.example.org/team/deep.git", Working { branch: "release".into(), upstream: "origin/release".into(), upstream_gone: true, ..Working::default() });
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("deep"));
    let l = h.record();
    assert!(!has_text(&l, "up to date"), "{:?}", l.texts());
    assert!(has_text(&l, "origin/release is not known here"), "{:?}", l.texts());
    assert!(has_text(&l, "Fetch"), "it says what to do: {:?}", l.texts());
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of the repository screen. Key decision: the screen uses no Tab key
/// of its own (a search of the sources found none), and the host does not offer the walk while a text field has the keyboard (`wants_keyboard`: the filter, a commit
/// message, a new branch, a clone address), so those fields keep their keys. Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = host(&MemGit::demo());
    h.event(&UiEvent::Tick);
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let Op::Hit(_, hit) = op {
            if matches!(hit.role, Role::Button | Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
}

/// KI-14301 (found on a real Mac mini 2026-12-14, test first): the buttons `Side by side` and `Keep long lines whole` of the diff did nothing when pressed, because their action
/// numbers (11 and 12) fell inside the number range of the Changes/History tab strip (10 to 33) and the strip took the press. A press must change the diff, as the keys v and w do.
#[test]
fn the_side_by_side_and_wrap_buttons_of_the_diff_change_the_diff_when_pressed() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.diff.layout(), DiffLayout::Unified);
    tap(&mut h, "Side by side");
    assert_eq!(h.app.diff.layout(), DiffLayout::Side, "the button Side by side turns the side by side layout on");
    assert!(names(&h.record()).iter().any(|n| n == "One column"), "and then offers One column");
    tap(&mut h, "One column");
    assert_eq!(h.app.diff.layout(), DiffLayout::Unified);
    let wrapped = h.app.diff_wrapped();
    tap(&mut h, if wrapped { "Keep long lines whole" } else { "Wrap long lines" });
    assert_eq!(h.app.diff_wrapped(), !wrapped, "the wrap button flips the wrapping");
}
