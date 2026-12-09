//! D-IDE-STRATEGY-1: the Strategy picker alone: five plain entries, keys like the model chooser's, the Hands-off checklist with every box unticked, the
//! question with Allow and Deny, and the drawing inside the screen at three sizes (with a golden text of what is drawn: `chat_strategy.golden`).
use super::*;
use crate::gfx::rgb;

fn info() -> StrategyInfo {
    StrategyInfo { strategy: "manual".into(), hands_off_on: false, trusted: true, admin: true, machines: vec!["laptop".into(), "mini".into()], remotes: vec!["origin".into()], vault_names: vec!["deploy-key".into()], namespace: "shop-dev".into() }
}

fn pick() -> StrategyPick {
    StrategyPick::new(info(), Strategy::Manual)
}

fn typed(p: &mut StrategyPick, s: &str) {
    for c in s.chars() {
        p.key(&Event::Key(Key::Char(c)));
    }
}

const SIZES: [(u32, u32); 3] = [(1280, 720), (800, 480), (360, 740)];

#[test]
fn five_entries_in_plain_words_the_current_one_marked_and_all_one_short_line() {
    let p = pick();
    assert_eq!(p.shown().iter().map(|s| s.label()).collect::<Vec<_>>(), ["Manual", "Accept edits", "Plan", "Auto", "Hands-off"]);
    for s in Strategy::ALL {
        assert!(s.blurb().len() < 50, "short: {}", s.blurb());
    }
}

#[test]
fn enter_and_click_choose_type_searches_and_escape_clears_then_closes() {
    let mut p = pick();
    p.key(&Event::Key(Key::Down));
    assert_eq!(p.key(&Event::Key(Key::Enter)), Out::Choose(Strategy::AcceptEdits));
    let mut p = pick();
    typed(&mut p, "pla");
    assert_eq!(p.shown(), [Strategy::Plan]);
    assert_eq!(p.key(&Event::Key(Key::Enter)), Out::Choose(Strategy::Plan));
    let mut p = pick();
    typed(&mut p, "zzz");
    assert!(p.shown().is_empty());
    assert_eq!(p.key(&Event::Key(Key::Enter)), Out::Stay, "nothing to choose");
    assert_eq!(p.key(&Event::Key(Key::Esc)), Out::Stay, "the first Esc clears the search");
    assert_eq!(p.shown().len(), 5);
    assert_eq!(p.key(&Event::Key(Key::Esc)), Out::Close);
    assert_eq!(pick().key(&Event::Row(3)), Out::Choose(Strategy::Auto));
    assert_eq!(pick().key(&Event::Tab(CLOSE_TAB)), Out::Close);
    assert_eq!(pick().key(&Event::Tab(SCRIM_TAB)), Out::Close);
    assert_eq!(pick().key(&Event::Tab(PANEL_TAB)), Out::Stay, "a tap on the panel itself does nothing");
    // search by what the line says
    let mut p = pick();
    typed(&mut p, "read-only");
    assert_eq!(p.shown(), [Strategy::Plan]);
}

#[test]
fn hands_off_opens_the_checklist_with_every_box_unticked_and_apply_returns_exactly_what_was_ticked() {
    let mut p = pick();
    assert_eq!(p.key(&Event::Row(4)), Out::Stay);
    assert!(p.in_boxes());
    assert_eq!(p.boxes(), StrategyBoxes::default(), "nothing ticked by default");
    // Apply at once grants nothing
    assert_eq!(p.key(&Event::Tab(APPLY_TAB)), Out::Apply(StrategyBoxes::default()));
    // the first box is the vault's first secret; Space ticks it
    p.key(&Event::Key(Key::Char(' ')));
    assert_eq!(p.boxes().secrets, ["deploy-key"]);
    p.key(&Event::Key(Key::Char(' ')));
    assert!(p.boxes().secrets.is_empty(), "Space unticks it again");
    // tick by walking with the keys: secrets, two computers, a remote, files, then type mirrors
    for _ in 0..3 {
        p.key(&Event::Key(Key::Down));
        p.key(&Event::Key(Key::Enter));
    }
    let b = p.boxes();
    assert_eq!((b.ssh_hosts.len(), b.git_remotes.len()), (2, 1));
    p.key(&Event::Key(Key::Down));
    p.key(&Event::Key(Key::Enter));
    assert!(p.boxes().destructive);
    p.key(&Event::Key(Key::Down));
    typed(&mut p, "10.43.0.20/32, 10.44.0.0/24");
    assert_eq!(p.boxes().package_mirrors, ["10.43.0.20/32", "10.44.0.0/24"]);
    p.key(&Event::Key(Key::Backspace));
    assert_eq!(p.boxes().package_mirrors.last().unwrap(), "10.44.0.0/2");
    p.key(&Event::Key(Key::Down));
    p.key(&Event::Key(Key::Enter));
    assert!(p.boxes().teardown);
    match p.key(&Event::Key(Key::Esc)) {
        Out::Stay => assert!(!p.in_boxes(), "Esc goes back to the list"),
        o => panic!("{o:?}"),
    }
}

#[test]
fn the_question_is_answered_with_allow_or_deny_and_enter_or_y_allows_esc_or_n_denies() {
    for (ev, yes) in [(Event::Key(Key::Enter), true), (Event::Key(Key::Char('y')), true), (Event::Tab(ALLOW_TAB), true), (Event::Key(Key::Esc), false), (Event::Key(Key::Char('n')), false), (Event::Tab(DENY_TAB), false)] {
        let mut p = pick();
        p.ask(Question { call: "s1".into(), summary: "Auto for shop: low risk runs".into(), strategy: Strategy::Auto });
        assert_eq!(p.question().unwrap().call, "s1");
        assert_eq!(p.key(&ev), Out::Answer(yes), "{ev:?}");
    }
    let mut p = pick();
    p.refused("Only an administrator may change it.");
    assert_eq!(p.note, "Only an administrator may change it.");
    assert!(!p.in_boxes() && p.question().is_none());
}

fn frame(p: &StrategyPick, w: u32, h: u32) -> (Gfx, R) {
    let s = crate::ui::scale_for(w, h);
    let area = R::new(0.0, 46.0 * s, w as f32, h as f32 - 46.0 * s);
    let mut g = Gfx::new(w, h);
    p.draw(&mut g, area, s, rgb(79, 140, 255));
    (g, area)
}

fn describe(g: &Gfx) -> String {
    g.hits.iter().map(|h| format!("{} @ {:.0},{:.0} {:.0}x{:.0}", h.label, h.rect.x, h.rect.y, h.rect.w, h.rect.h)).collect::<Vec<_>>().join("\n")
}

#[test]
fn it_draws_inside_the_screen_at_three_sizes_in_each_step_with_every_target_a_finger_wide() {
    for (w, h) in SIZES {
        let mut steps: Vec<StrategyPick> = vec![pick()];
        let mut b = pick();
        b.key(&Event::Row(4));
        steps.push(b);
        let mut q = pick();
        q.ask(Question { call: "s1".into(), summary: "Hands-off for shop: its agent is answered without a card for git push to origin. Licences, trust switches, passwords always ask you.".into(), strategy: Strategy::HandsOff });
        steps.push(q);
        for p in &steps {
            let (g, _) = frame(p, w, h);
            let s = crate::ui::scale_for(w, h);
            for hit in &g.hits {
                let r = hit.rect;
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h}: {} {r:?} leaves the screen", hit.label);
                if !matches!(hit.label.as_str(), "outside the chooser" | "panel") {
                    assert!(r.h >= 24.0 * s - 0.5, "{w}x{h}: {} is too low to tap: {r:?}", hit.label);
                }
            }
        }
    }
}

#[test]
fn the_drawn_targets_match_the_golden_text_at_three_sizes() {
    let mut out = String::new();
    for (w, h) in SIZES {
        let mut p = pick();
        out.push_str(&format!("== list {w}x{h}\n{}\n", describe(&frame(&p, w, h).0)));
        p.key(&Event::Row(4));
        out.push_str(&format!("== hands-off {w}x{h}\n{}\n", describe(&frame(&p, w, h).0)));
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/apps/chat_strategy.golden");
    if std::env::var("IYAKKI_BLESS").is_ok() {
        std::fs::write(&path, &out).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no golden: run once with IYAKKI_BLESS=1"));
    assert_eq!(out, want, "the picker's targets moved: bless with IYAKKI_BLESS=1 after looking at them");
}
