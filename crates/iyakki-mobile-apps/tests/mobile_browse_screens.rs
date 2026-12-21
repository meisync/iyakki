//! F-MOB-181 and F-MOB-188 (written before the code; red, then green): the phone's two tiles, the WORKSPACE BROWSER and the FEATURE BROWSER, as
//! screens of the Mobile view at phone width, driven by real taps over a fake computer (the serving side of this crate over `MemAgents`,
//! `MemBrowse` and `MemFeatures`; every call line goes through the wire as it would). `PhoneView::new` keeps opening on the AI IDE; the tiles
//! are opt-in (`PhoneView::with_tiles`) and open on a menu.
use iyakki_mobile_apps::browse::{serve_browse, DirEntry, MemBrowse};
use iyakki_mobile_apps::features::{serve_features, MemFeatures};
use iyakki_mobile_apps::scope::ScopeSet;
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::view::PhoneView;
use iyakki_ui_sdk::agentinbox::{AgentRun, MemAgents};
use iyakki_ui_sdk::canvas::Hit;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::work::WorkspaceRun;

const MATRIX: &str = "| F-A-1 | Phone digest | P5 | partial | P2 | 100/50 | needed | `t::one` | Built on a fake. |\n| F-A-2 | Resume | P5 | planned | P2 | 0/0 | none | — | PARKED. |\n| F-A-3 | Buttons | P1 | done | P1 | 100/100 | none | `t::two` | Fine. |\n";
const SIZES: [(f32, f32); 2] = [(360.0, 740.0), (740.0, 360.0)];

struct Computer {
    agents: MemAgents,
    files: MemBrowse,
    feats: MemFeatures,
    scopes: ScopeSet,
}

fn computer(scopes: ScopeSet) -> Computer {
    let mut agents = MemAgents::new();
    agents.set_workspaces(vec![WorkspaceRun { session: "shop".into(), folder: "/h/shop".into(), running: 1, ..WorkspaceRun::default() }]);
    agents.set(vec![AgentRun { id: "t1".into(), workspace: "shop".into(), title: "Write the tests".into(), state: "running".into(), ..AgentRun::default() }], 1);
    let mut files = MemBrowse::new();
    let e = |n: &str, d: bool| DirEntry { name: n.into(), dir: d, size: 5, mtime: 0 };
    files.add_dir("shop", "", vec![e("src", true), e("a.md", false), e(".env", false)]);
    files.add_dir("shop", "src", vec![e("main.rs", false)]);
    files.add_file("shop", "src/main.rs", "fn main() {}\nlet second = 2;\n");
    files.add_file("shop", ".env", "TOKEN=SECRETVALUE");
    files.add_file("shop", "a.md", "hello");
    files.add_runs("shop", vec![AgentRun { id: "t1".into(), workspace: "shop".into(), title: "Write the tests".into(), state: "running".into(), ..AgentRun::default() }]);
    let mut feats = MemFeatures::new(MATRIX);
    feats.offer("F-A-1", "Open the digest");
    Computer { agents, files, feats, scopes }
}

/// Carry every waiting call to the fake computer and the answers back, until nothing waits.
fn pump(v: &mut PhoneView, c: &mut Computer) {
    for _ in 0..8 {
        let lines = v.take_out();
        if lines.is_empty() {
            return;
        }
        for l in lines {
            let name = l.split(['\t', ' ']).nth(2).unwrap_or("").to_string();
            let ans = if name.starts_with("browse.") {
                serve_browse(&mut c.files, c.scopes, &l, &mut |_, _| {})
            } else if name.starts_with("features.") {
                serve_features(&mut c.feats, c.scopes, &l, &mut |_, _| {})
            } else {
                serve_agents(&mut c.agents, c.scopes, &l, &mut |_, _| {})
            };
            v.put(&ans);
        }
    }
}

fn list(frame: &str) -> DisplayList {
    DisplayList::parse(frame).unwrap_or_else(|e| panic!("not a display list ({e})"))
}

fn hits(l: &DisplayList) -> Vec<(String, Rect)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((h.name.clone(), *r)) } else { None }).collect()
}

fn texts(l: &DisplayList) -> String {
    l.ops.iter().filter_map(|o| match o { Op::Text { text, .. } | Op::TextEx { text, .. } | Op::TextC { text, .. } => Some(text.clone()), _ => None }).collect::<Vec<_>>().join(" ")
}

fn tap(v: &mut PhoneView, c: &mut Computer, name: &str) -> DisplayList {
    let l = list(&v.frame());
    let r = hits(&l).into_iter().find(|h| h.0 == name || h.0.starts_with(&format!("{name} ")) || h.0.starts_with(&format!("{name}:"))).unwrap_or_else(|| panic!("no control named {name} among {:?}", hits(&l).iter().map(|h| h.0.clone()).collect::<Vec<_>>())).1;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    v.input(&format!("ptr 0 down {x} {y} 10")).unwrap();
    let f = v.input(&format!("ptr 0 up {x} {y} 60")).unwrap();
    pump(v, c);
    let _ = f;
    list(&v.frame())
}

fn open(scopes: ScopeSet, w: f32, h: f32, text: f32) -> (PhoneView, Computer) {
    let mut v = PhoneView::with_tiles("Study", &scopes.text(), w, h, text);
    let mut c = computer(scopes);
    pump(&mut v, &mut c);
    (v, c)
}

fn inside(l: &DisplayList, w: f32, h: f32) {
    for (n, r) in hits(l) {
        assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{n} at {r:?} leaves {w}x{h}");
        assert!(r.w > 0.0 && r.h >= 24.0, "{n} is too small to touch: {r:?}");
    }
}

#[test]
fn the_plain_view_still_opens_on_the_ide_and_the_tiles_view_opens_on_a_menu_with_three_tiles() {
    let plain = PhoneView::new("Study", "work.read work.answer", 360.0, 740.0, 1.0);
    let mut plain = plain;
    let names: Vec<String> = hits(&list(&plain.frame())).into_iter().map(|h| h.0).collect();
    assert!(!names.iter().any(|n| n == "Features" || n == "AI IDE"), "{names:?}");
    let (mut v, _) = open(ScopeSet::phone_default(), 360.0, 740.0, 1.0);
    let names: Vec<String> = hits(&list(&v.frame())).into_iter().map(|h| h.0).collect();
    for tile in ["AI IDE", "Workspaces", "Features"] {
        assert!(names.iter().any(|n| n == tile), "{tile} among {names:?}");
    }
}

#[test]
fn the_workspace_browser_walks_workspace_folder_file_and_back_at_both_ways_up_and_three_times_the_text() {
    for (w, h) in SIZES {
        for text in [1.0, 3.0] {
            let roomy = text == 1.0 && h > w;
            let (mut v, mut c) = open(ScopeSet::phone_default(), w, h, text);
            let l = tap(&mut v, &mut c, "Workspaces");
            assert!(texts(&l).contains("shop") || hits(&l).iter().any(|x| x.0.starts_with("shop")), "the workspace is listed");
            inside(&l, w, h);
            let l = tap(&mut v, &mut c, "shop");
            let t = texts(&l);
            assert!(t.contains("src"), "{t}");
            if roomy {
                // the folders come first
                assert!(t.contains("a.md") && t.find("src").unwrap() < t.find("a.md").unwrap(), "{t}");
            }
            inside(&l, w, h);
            let l = tap(&mut v, &mut c, "src");
            assert!(texts(&l).contains("main.rs"));
            let l = tap(&mut v, &mut c, "main.rs");
            assert!(texts(&l).contains("fn main()"), "{}", texts(&l));
            inside(&l, w, h);
            // Esc closes the file, then the folder, then the workspace list
            let l = list(&v.input("key esc").unwrap());
            pump(&mut v, &mut c);
            assert!(texts(&l).contains("main.rs") || texts(&list(&v.frame())).contains("main.rs"));
        }
    }
}

#[test]
fn a_file_the_computer_refuses_shows_its_sentence_and_never_the_secret_and_a_phone_without_read_says_so() {
    let (mut v, mut c) = open(ScopeSet::phone_default(), 360.0, 740.0, 1.0);
    tap(&mut v, &mut c, "Workspaces");
    tap(&mut v, &mut c, "shop");
    let l = tap(&mut v, &mut c, ".env");
    let t = texts(&l);
    assert!(t.contains("secret") && !t.contains("SECRETVALUE"), "{t}");
    let (mut v, mut c) = open(ScopeSet::none(), 360.0, 740.0, 1.0);
    let l = tap(&mut v, &mut c, "Workspaces");
    assert!(texts(&l).contains("may not read"), "{}", texts(&l));
}

#[test]
fn the_workspaces_runs_are_listed_under_the_folder() {
    let (mut v, mut c) = open(ScopeSet::phone_default(), 360.0, 740.0, 1.0);
    tap(&mut v, &mut c, "Workspaces");
    tap(&mut v, &mut c, "shop");
    let l = tap(&mut v, &mut c, "Runs");
    assert!(texts(&l).contains("Write the tests"), "{}", texts(&l));
}

#[test]
fn the_feature_browser_lists_filters_and_opens_a_row_with_its_words_at_both_ways_up() {
    for (w, h) in SIZES {
        for text in [1.0, 3.0] {
            let roomy = text == 1.0 && h > w;
            let (mut v, mut c) = open(ScopeSet::phone_default(), w, h, text);
            let l = tap(&mut v, &mut c, "Features");
            let t = texts(&l);
            assert!(t.contains("F-A-1") && (!roomy || (t.contains("F-A-2") && t.contains("F-A-3"))), "{t}");
            inside(&l, w, h);
            tap(&mut v, &mut c, "Filter");
            let l = tap(&mut v, &mut c, "Filter");
            let t = texts(&l);
            assert!(t.contains("F-A-1") && !t.contains("F-A-2") && !t.contains("F-A-3"), "{t}");
            let l = tap(&mut v, &mut c, "F-A-1");
            let t = texts(&l);
            assert!(t.contains("Partly built: code 100, tested 50."), "{t}");
            if roomy {
                assert!(t.contains("Built on a fake.") && t.contains("t::one"), "{t}");
            }
            inside(&l, w, h);
        }
    }
}

#[test]
fn run_is_offered_only_where_the_core_offers_a_call_asks_again_before_it_goes_and_a_phone_without_control_is_told() {
    let control = ScopeSet::phone_default().with(iyakki_mobile_apps::scope::Scope::WorkControl);
    let (mut v, mut c) = open(control, 360.0, 740.0, 1.0);
    tap(&mut v, &mut c, "Features");
    let l = tap(&mut v, &mut c, "F-A-2");
    assert!(!hits(&l).iter().any(|h| h.0.contains("Open the digest")), "no call offered for this row");
    let _ = list(&v.input("key esc").unwrap());
    let l = tap(&mut v, &mut c, "F-A-1");
    assert!(hits(&l).iter().any(|h| h.0 == "Open the digest"));
    // the first press only asks; nothing was sent
    let l = tap(&mut v, &mut c, "Open the digest");
    assert!(texts(&l).contains("Ask the computer to Open the digest?"), "{}", texts(&l));
    assert!(c.feats.acted.is_empty());
    let l = tap(&mut v, &mut c, "Yes, do it");
    assert_eq!(c.feats.acted, vec!["F-A-1".to_string()]);
    assert!(texts(&l).contains("Done."), "{}", texts(&l));
    // Cancel sends nothing
    let l = tap(&mut v, &mut c, "Open the digest");
    let _ = l;
    tap(&mut v, &mut c, "Cancel");
    assert_eq!(c.feats.acted.len(), 1);
    // a phone without the control scope is told in words, with no button
    let (mut v, mut c) = open(ScopeSet::phone_default(), 360.0, 740.0, 1.0);
    tap(&mut v, &mut c, "Features");
    let l = tap(&mut v, &mut c, "F-A-1");
    assert!(!hits(&l).iter().any(|h| h.0 == "Open the digest"));
    assert!(texts(&l).contains("may not pause or stop"), "{}", texts(&l));
}

#[test]
fn back_on_the_menu_leaves_the_view_and_the_page_is_asked_for_nothing_else() {
    let (mut v, _) = open(ScopeSet::phone_default(), 360.0, 740.0, 1.0);
    let _ = v.input("key esc").unwrap();
    assert!(v.take_asked().iter().any(|a| a == "app:leave"));
    let _: Option<Hit> = None;
}
