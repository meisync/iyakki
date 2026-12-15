//! F-SDK-2101: folded YAML, by the pure function, by the key and the button, and by the chat tool.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::yamlfold::{fold, label, next, MAX_FOLD};
use super::*;

fn lines(s: &str) -> Vec<String> {
    s.lines().map(str::to_string).collect()
}

const POD: &str = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: web\n  labels:\n    app: web\n    tier: front\n  managedFields:\n  - manager: kubectl\n    fields:\n      f:spec: {}\nspec:\n  containers:\n  - name: app\n    image: nginx\nstatus:\n  phase: Running";

#[test]
fn level_zero_is_every_line_and_a_level_folds_the_blocks_below_it_into_their_parent_with_a_count() {
    let y = lines(POD);
    assert_eq!(fold(&y, 0), y);
    let one = fold(&y, 1);
    assert!(one.contains(&"metadata:".to_string()) && one.contains(&"  name: web".to_string()));
    assert!(one.contains(&"  labels: ... (2 lines)".to_string()), "{one:?}");
    assert!(!one.iter().any(|l| l.contains("tier")), "a folded line is gone: {one:?}");
    assert!(one.contains(&"  managedFields: ... (3 lines)".to_string()), "{one:?}");
    assert_eq!(one.last().map(String::as_str), Some("  phase: Running"));
    let two = fold(&y, 2);
    assert!(two.contains(&"    app: web".to_string()), "level 2 shows the labels again");
    assert!(two.len() > one.len() && two.len() < y.len() + 1);
    // a list item belongs one level in
    assert!(fold(&y, 1).iter().all(|l| !l.starts_with("  - manager")));
}

#[test]
fn a_fold_never_loses_words_without_a_sign_and_odd_input_is_safe() {
    let y = lines(POD);
    for level in 0..=MAX_FOLD {
        let f = fold(&y, level);
        let hidden: usize = f.iter().filter_map(|l| l.rsplit_once(" ... (").and_then(|(_, n)| n.split(' ').next()).and_then(|n| n.parse::<usize>().ok())).sum();
        assert_eq!(f.len() + hidden, y.len(), "level {level}: every line is shown or counted");
    }
    assert!(fold(&[], 2).is_empty());
    assert_eq!(fold(&lines("a:\n\n  b: 1\n"), 1), lines("a:\n\n  b: 1"));
    let deep = lines("a:\n  b:\n    c:\n      d: 1\n");
    assert_eq!(fold(&deep, 1), vec!["a:".to_string(), "  b: ... (2 lines)".to_string()]);
    assert_eq!(next(0), 1);
    assert_eq!(next(MAX_FOLD), 0);
    assert_eq!(label(0), "Fold: off");
    assert_eq!(label(1), "Fold: 1 level");
    assert_eq!(label(3), "Fold: 3 levels");
}

fn host(mem: &MemK8s) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn tap(h: &mut Host<K8sApp>, name: &str) {
    let l = h.record();
    let (x, y) = l
        .ops
        .iter()
        .find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
        .unwrap_or_else(|| panic!("no control {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_yaml_tab_folds_by_the_key_the_button_and_the_tool_and_only_on_that_tab() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(!has_control(&h.record(), "Fold: off"), "no fold button on the Summary tab");
    h.event(&UiEvent::Key(UiKey::Char('2')));
    assert_eq!(h.app.tab(), Tab::Yaml);
    let plain = h.record();
    assert!(has_control(&plain, "Fold: off"));
    h.event(&UiEvent::Key(UiKey::Char('z')));
    assert_eq!(h.app.fold_level(), 1);
    let folded = h.record();
    assert!(has_control(&folded, "Fold: 1 level"));
    assert!(folded.texts().iter().any(|t| *t == "  labels: ... (2 lines)"), "{:?}", folded.texts());
    assert!(plain.texts().iter().any(|t| *t == "    tier: front") && !folded.texts().iter().any(|t| *t == "    tier: front"));
    tap(&mut h, "Fold: 1 level");
    assert_eq!(h.app.fold_level(), 2);
    h.app.run_tool("k8s_yaml_fold", "{\"levels\":0}").unwrap();
    assert_eq!(h.app.fold_level(), 0);
    let said = h.app.run_tool("k8s_yaml_fold", "{\"levels\":3}").unwrap();
    assert!(said.contains("3 levels"), "{said}");
    assert!(h.app.run_tool("k8s_yaml_fold", "{\"levels\":9}").unwrap_err().contains("at most 3"));
    assert!(h.app.run_tool("k8s_yaml_fold", "{}").is_err());
    h.event(&UiEvent::Key(UiKey::Char('1')));
    h.event(&UiEvent::Key(UiKey::Char('z')));
    assert_eq!(h.app.fold_level(), 3, "z does nothing off the YAML tab");
}

#[test]
fn a_long_yaml_line_goes_on_in_the_next_row_and_is_never_cut_at_any_width() {
    let mem = MemK8s::demo();
    let long = format!("  note: {}", "a long line of words that does not fit a narrow pane and so goes on in the next row ".repeat(3).trim_end());
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let mut h = Host::new(K8sApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        h.event(&UiEvent::Key(UiKey::Down));
        h.event(&UiEvent::Key(UiKey::Enter));
        h.event(&UiEvent::Key(UiKey::Char('2')));
        let l = h.record();
        let texts = l.texts();
        assert!(!texts.iter().any(|t| t.contains('\u{2026}') && t.contains("note")), "no ellipsis at {w}: {texts:?}");
        // the rows of the note, in order, put together are the line
        let start = texts.iter().position(|t| t.starts_with("  note: ")).unwrap_or_else(|| panic!("the note line is drawn at {w}: {texts:?}"));
        let mut got = String::new();
        for t in &texts[start..] {
            if t.starts_with("  labels:") {
                break;
            }
            got.push_str(t);
        }
        assert_eq!(got, long, "at {w}");
        if w == 360 {
            assert!(texts[start..].iter().take_while(|t| !t.starts_with("  labels:")).count() > 1, "a narrow pane needs more than one row");
        }
    }
}
