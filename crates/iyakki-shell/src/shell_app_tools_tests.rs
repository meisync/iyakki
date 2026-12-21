//! The chat tools of the open SDK apps reach the core (F-SDK-2480, D-APPTOOLS-01): the shell tells the core what the open apps offer, runs the call the
//! assistant made in the app, answers it, and offers nothing while the screen is locked or the app is closed. The core here is the fake one with the real broker.

use super::tests::*;
use super::*;
use iyakki_core_api::apptools::{OfferedTools as _, ToolCall};
use iyakki_core_fake::FakeCore;

fn rig(tag: &str) -> (Shell, Arc<FakeCore>) {
    let (mut sh, _) = shell_with_users(tag);
    let core = Arc::new(FakeCore::new());
    sh.set_core_for_test(core.clone());
    login(&mut sh, "root", "rootpass12");
    (sh, core)
}

fn tick(sh: &mut Shell, n: usize) {
    for _ in 0..n {
        sh.handle(&Event::Tick);
    }
}

fn open_pdf(sh: &mut Shell) {
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "pdf").unwrap();
    sh.open_for_test(PApp::Pdf);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
}

fn names(core: &FakeCore) -> Vec<String> {
    core.app_tools_fake().listed("root").into_iter().map(|t| t.name).collect()
}

#[test]
fn the_tools_of_the_open_sdk_app_reach_the_core_with_the_apps_prefix_and_a_call_runs_in_the_app() {
    let (mut sh, core) = rig("apptools-open");
    assert!(names(&core).is_empty(), "nothing is open");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    let n = names(&core);
    assert!(n.contains(&"pdf__pdf_view_status".to_string()) && n.contains(&"pdf__pdf_view_open".to_string()), "{n:?}");
    let listed = core.app_tools_fake().listed("root");
    assert!(listed.iter().find(|t| t.name == "pdf__pdf_view_open").unwrap().ask, "an asking tool stays asking");
    assert!(!listed.iter().find(|t| t.name == "pdf__pdf_view_status").unwrap().ask);
    // the assistant calls a tool: the call waits at the core, the shell takes it on a heartbeat, runs it in the app and answers
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "pdf__pdf_view_status", "{}"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    assert_eq!(call.join().unwrap().unwrap(), "No PDF is open in the reader.");
}

#[test]
fn an_app_that_refuses_gives_the_assistant_its_sentence() {
    let (mut sh, core) = rig("apptools-refuse");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "pdf__pdf_view_goto", r#"{"page":3}"#));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    let e = call.join().unwrap().unwrap_err();
    assert!(!e.is_empty() && !e.contains("not offered"), "the app answered, in words: {e}");
}

#[test]
fn closing_the_app_takes_its_tools_away_at_once() {
    let (mut sh, core) = rig("apptools-close");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(!names(&core).is_empty());
    sh.screen = Screen::Launcher;
    sh.stash = None;
    // the person's switch off takes every tool away at once, closed or open (a closed app's tools are offered without it being open, KI-22400)
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "off").unwrap();
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "the switch is off: {:?}", names(&core));
    let e = core.app_tools_fake().call("root", "pdf__pdf_view_status", "{}").unwrap_err();
    assert!(e.contains("not offered"), "{e}");
}

#[test]
fn a_locked_screen_offers_nothing_and_a_call_that_reaches_the_shell_anyway_is_refused_in_words() {
    let (mut sh, core) = rig("apptools-lock");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(!names(&core).is_empty());
    assert!(sh.lock_screen("test"));
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "the screen is locked");
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "pdf".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("locked"), "{e}");
}

#[test]
fn a_call_for_an_app_that_is_not_open_is_refused_by_name_and_the_open_apps_are_not_asked() {
    let (mut sh, _core) = rig("apptools-unknown");
    open_pdf(&mut sh);
    tick(&mut sh, 3);
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "voice".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("voice") && e.contains("not open"), "{e}");
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "pdf".into(), tool: "no_such_tool".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("not open"), "a tool the app does not list is not run: {e}");
}

// F-SDK-7483 (added 2026-12-02): SAMPLE's three tools through the shell and the core. To remove: delete this test and `app_tools`/`run_app_tool` of `SampleTile` (sample.rs).
fn open_sample(sh: &mut Shell) {
    sh.open_for_test(PApp::Sample);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
}

fn call_through_the_shell(sh: &mut Shell, core: &Arc<FakeCore>, name: &'static str, args: &'static str) -> Result<String, String> {
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", name, args));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    call.join().unwrap()
}

#[test]
fn sample_offers_its_three_tools_with_its_prefix_answers_a_call_audited_by_name_and_takes_them_away_when_it_closes() {
    let (mut sh, core) = rig("apptools-sample");
    assert!(names(&core).is_empty(), "nothing is open");
    open_sample(&mut sh);
    tick(&mut sh, 45);
    let mut n: Vec<String> = names(&core).into_iter().filter(|x| x.starts_with("sample__")).collect();
    n.sort();
    assert_eq!(n, vec!["sample__add_note".to_string(), "sample__check_note".to_string(), "sample__list_notes".to_string()]);
    let listed = core.app_tools_fake().listed("root");
    let asks = |name: &str| listed.iter().find(|t| t.name == name).unwrap().ask;
    assert!(asks("sample__add_note") && asks("sample__check_note") && !asks("sample__list_notes"), "the two that change the list ask, listing does not");
    // a call is answered by SAMPLE (its own notes, on the core's storage)
    let first = call_through_the_shell(&mut sh, &core, "sample__add_note", r#"{"text":"buy tea"}"#).unwrap();
    assert!(first.to_lowercase().contains("buy tea"), "{first}");
    let listing = call_through_the_shell(&mut sh, &core, "sample__list_notes", "{}").unwrap();
    assert!(listing.contains("buy tea"), "{listing}");
    // audited by the names of the app and the tool, never the words of the note
    let a = core.app_tools_fake().audit().join("\n");
    assert!(a.contains("call root sample:add_note done") && a.contains("call root sample:list_notes done") && !a.contains("buy tea"), "{a}");
    // closed: gone at once, and a call is refused as not offered
    sh.screen = Screen::Launcher;
    sh.stash = None;
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "off").unwrap();
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "the switch is off: {:?}", names(&core));
    assert!(core.app_tools_fake().call("root", "sample__list_notes", "{}").unwrap_err().contains("not offered"));
}

/// F-SDK-2903 (TDD, 2026-12-02): the person's own switch `shell/app-tools-offer = off` keeps every open app's tools from the assistant; turning it back
/// on (or removing the key) offers them again. The shell reads the switch from the core's app data for the signed-in person, so it is per person.
#[test]
fn a_persons_switch_stops_the_offer_of_the_open_apps_tools_and_turning_it_on_brings_them_back() {
    let (mut sh, core) = rig("apptools-switch");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(names(&core).contains(&"pdf__pdf_view_status".to_string()), "offered by default");
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "off").unwrap();
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "the switch is off: nothing is offered, got {:?}", names(&core));
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "on").unwrap();
    tick(&mut sh, 45);
    assert!(names(&core).contains(&"pdf__pdf_view_status".to_string()), "on again: offered again");
    // a call that reaches the shell while the switch is off is refused in words and the app is not asked
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "off").unwrap();
    let call = ToolCall { id: "1".into(), app: "pdf".into(), tool: "pdf_view_status".into(), args: "{}".into() };
    let e = sh.run_app_tool_call(&call).unwrap_err();
    assert!(e.contains("switched off"), "{e}");
}

// F-SDK-2903, test-phase 2026-12-04 (lane test-sdk3): which words of the switch stop the offer (only `off`, with or without spaces round it), and that a person
// whose key says anything else keeps the offer; the refusal names the switch and the app is not asked.
#[test]
fn only_the_word_off_stops_the_offer_and_a_padded_off_does_too_and_any_other_word_leaves_it_on() {
    let (mut sh, core) = rig("apptools-words");
    open_pdf(&mut sh);
    tick(&mut sh, 45);
    assert!(names(&core).contains(&"pdf__pdf_view_status".to_string()));
    for word in [" off ", "off\n"] {
        sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", word).unwrap();
        tick(&mut sh, 45);
        assert!(names(&core).is_empty(), "{word:?} stops the offer, got {:?}", names(&core));
    }
    for word in ["on", "", "maybe"] {
        sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", word).unwrap();
        tick(&mut sh, 45);
        assert!(names(&core).contains(&"pdf__pdf_view_status".to_string()), "{word:?} leaves the offer on");
    }
    // a refused call does not reach the app: the app answers a view status, the refusal never does
    sh.cx_for_test().unwrap().core.app_data().set("root", "shell", "app-tools-offer", "off").unwrap();
    let call = ToolCall { id: "9".into(), app: "pdf".into(), tool: "pdf_view_open".into(), args: "{\"path\":\"/x.pdf\"}".into() };
    let e = sh.run_app_tool_call(&call).unwrap_err();
    assert!(e.contains("switched off") && !e.contains("/x.pdf"), "{e}");
}

// KI-22400 (TDD, 2026-12-15): the tools of an app that is NOT in front are reachable by the assistant: an app in the background, and an installed app that is
// closed (the shell keeps a screenless copy of it). The core asks, audits and cards them exactly as for an open app; nothing comes to the foreground.
const MANY: usize = 900;

fn choose_pdf(sh: &Shell) {
    // the new screens are the default of nearly every app now, and the core takes at most `MAX_TOOLS` (150) tools: the apps before PDF fill that (KI-26401),
    // so this test keeps only PDF on the new screens
    go_classic(sh, "root", &["pdf"]);
}

#[test]
fn the_tools_of_an_installed_app_that_was_never_opened_are_offered_with_their_ask_flag_and_the_screen_stays_where_it_was() {
    let (mut sh, core) = rig("apptools-closed");
    choose_pdf(&sh);
    assert_eq!(sh.screen_name(), "launcher");
    tick(&mut sh, MANY);
    let listed = core.app_tools_fake().listed("root");
    assert!(listed.iter().any(|t| t.name == "pdf__pdf_view_status" && !t.ask), "a closed app's read is offered: {:?}", names(&core));
    assert!(listed.iter().find(|t| t.name == "pdf__pdf_view_open").unwrap().ask, "an asking tool stays asking");
    assert_eq!(listed.iter().filter(|t| t.name == "pdf__pdf_view_status").count(), 1, "listed once");
    assert_eq!(sh.screen_name(), "launcher", "nothing came to the foreground");
    // the chat's own tools and Settings reach the assistant another way and are not offered twice
    assert!(!listed.iter().any(|t| t.name.starts_with("chat__") || t.name.starts_with("settings__")), "{:?}", names(&core));
}

// F-SDK-220 (seen in a QEMU guest 2026-12-20): USAGE has no older screen and no switch, the shell opened its SDK screen itself, and so the closed
// app had no screenless copy: `usage_report` was in the assistant's list only while USAGE was in front. Closed, it offers its tools like PDF does,
// whatever the person chose for the apps that do have a switch.
#[test]
fn the_closed_usage_app_offers_its_tools_whatever_the_persons_choice() {
    let (mut sh, core) = rig("apptools-closed-usage");
    go_classic(&sh, "root", &["usage"]);
    tick(&mut sh, MANY);
    let n = names(&core);
    assert!(n.contains(&"usage__usage_report".to_string()), "the closed usage app does not offer usage__usage_report: {:?}", n.iter().filter(|x| !x.starts_with("shell__")).take(12).collect::<Vec<_>>());
    assert_eq!(sh.screen_name(), "launcher", "nothing opened on the screen");
}

// F-SDK-220: what the assistant set in a closed app is what the person sees when the app is opened: the screenless copy that took the call
// becomes the screen (before, the opened screen was a new one and the view the tool had set was gone).
#[test]
fn opening_a_closed_app_shows_what_its_tool_set_while_it_was_closed() {
    let (mut sh, core) = rig("apptools-closed-open");
    tick(&mut sh, MANY);
    let r = sh.run_app_tool_call(&ToolCall { id: "u1".into(), app: "usage".into(), tool: "usage_view_set".into(), args: "{\"range\":\"year\"}".into() }).unwrap();
    assert_eq!(r, "The screen shows year for you.");
    sh.open_for_test(PApp::Usage);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:usage");
    let r = sh.run_app_tool_call(&ToolCall { id: "u2".into(), app: "usage".into(), tool: "usage_report".into(), args: "{}".into() }).unwrap();
    assert_eq!(r, "No model calls in the last year for you.", "the opened screen kept the range the tool had set");
    tick(&mut sh, MANY);
    let n = names(&core);
    assert_eq!(n.iter().filter(|x| *x == "usage__usage_report").count(), 1, "the open app is listed once: {n:?}");
}

#[test]
fn a_call_for_a_closed_apps_tool_runs_in_its_screenless_copy_and_is_audited_by_the_shell() {
    let (mut sh, core) = rig("apptools-closed-call");
    choose_pdf(&sh);
    tick(&mut sh, MANY);
    let r = call_through_the_shell(&mut sh, &core, "pdf__pdf_view_status", "{}").unwrap();
    assert_eq!(r, "No PDF is open in the reader.");
    assert_eq!(sh.screen_name(), "launcher", "the app did not open");
    let a = core.app_tools_fake().audit().join("\n");
    assert!(a.contains("call root pdf:pdf_view_status done"), "{a}");
}

#[test]
fn an_app_in_the_background_keeps_offering_its_tools_and_opening_a_closed_app_lists_it_once() {
    let (mut sh, core) = rig("apptools-bg");
    choose_pdf(&sh);
    open_pdf(&mut sh);
    assert!(sh.minimize_app(), "pdf goes to the background");
    tick(&mut sh, MANY);
    let n = names(&core);
    assert_eq!(n.iter().filter(|x| *x == "pdf__pdf_view_status").count(), 1, "{n:?}");
    let r = sh.run_app_tool_call(&ToolCall { id: "b".into(), app: "pdf".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap();
    assert_eq!(r, "No PDF is open in the reader.");
    assert_eq!(sh.screen_name(), "launcher", "the background app stays in the background");
}

#[test]
fn a_locked_screen_and_a_sign_out_drop_the_closed_apps_too() {
    let (mut sh, core) = rig("apptools-closed-lock");
    choose_pdf(&sh);
    tick(&mut sh, MANY);
    assert!(!names(&core).is_empty());
    assert!(sh.lock_screen("test"));
    tick(&mut sh, 45);
    assert!(names(&core).is_empty(), "locked: {:?}", names(&core));
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "pdf".into(), tool: "pdf_view_status".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("locked"), "{e}");
}

#[test]
fn an_app_the_persons_role_may_not_open_is_not_offered_closed_either() {
    let (mut sh, core) = rig("apptools-closed-policy");
    choose_pdf(&sh);
    tick(&mut sh, MANY);
    let e = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "chat".into(), tool: "anything".into(), args: "{}".into() }).unwrap_err();
    assert!(e.contains("not open"), "the Chat app is never a closed app: {e}");
    assert!(core.app_tools_fake().call("root", "chat__anything", "{}").is_err());
}

// KI-24300: the shell's own tool `tales_show` (offered whether or not Tales is open) brings Tales to the front on a saved story; the core's `tales_story_add` calls it.
// To remove: delete this test, the `tales_show` arm of `run_app_tool_call` and its entry in `open_app_tools`.
#[test]
fn the_shells_tales_show_tool_is_offered_with_nothing_open_and_brings_tales_to_the_front() {
    let (mut sh, core) = rig("apptools-talesshow");
    tick(&mut sh, 45);
    let listed = core.app_tools_fake().listed("root");
    let t = listed.iter().find(|t| t.name == "shell__tales_show").expect("offered while nothing is open");
    assert!(t.ask, "a call of the assistant itself asks first");
    assert!(sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "shell".into(), tool: "tales_show".into(), args: "{}".into() }).is_err(), "an id is needed");
    let said = sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "shell".into(), tool: "tales_show".into(), args: "{\"id\":\"the-moon-boat\"}".into() }).unwrap();
    assert!(said.contains("Tales"), "{said}");
    assert!(matches!(&sh.screen, Screen::App(_, PApp::Tales)), "Tales is in front");
}

// KI-30301: the shell's own tool `app_open` (offered with nothing open) puts the named app in front; the core's `app_open` calls it.
// To remove: delete this test, the `app_open` arm of `run_app_tool_call` and its entry in `open_app_tools`.
#[test]
fn the_shells_app_open_tool_is_offered_opens_an_allowed_app_by_id_or_title_and_refuses_the_rest() {
    let (mut sh, core) = rig("apptools-appopen");
    tick(&mut sh, 45);
    let listed = core.app_tools_fake().listed("root");
    let t = listed.iter().find(|t| t.name == "shell__app_open").expect("offered while nothing is open");
    assert!(t.ask);
    let call = |sh: &mut Shell, a: &str| sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "shell".into(), tool: "app_open".into(), args: a.into() });
    assert!(call(&mut sh, "{}").is_err(), "an app is needed");
    let e = call(&mut sh, "{\"app\":\"nope\"}").unwrap_err();
    assert!(e.contains("tales") && e.contains("nope"), "the list of valid ids: {e}");
    let said = call(&mut sh, "{\"app\":\"Tales\"}").unwrap();
    assert!(said.contains("tales"), "{said}");
    assert!(matches!(&sh.screen, Screen::App(_, PApp::Tales)), "Tales is in front");
}

// KI-36201: BOARD is a tab of the AI IDE and has no app id of its own, so `app_open board` was refused ("there is no app `board` you can open"); it now brings the IDE to the front,
// where the Board tab and its tools are, and the refusal still lists only real ids.
#[test]
fn the_shells_app_open_tool_takes_board_to_the_ide_where_the_board_tab_is() {
    let (mut sh, _core) = rig("apptools-appopen-board");
    tick(&mut sh, 45);
    let call = |sh: &mut Shell, a: &str| sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "shell".into(), tool: "app_open".into(), args: a.into() });
    let said = call(&mut sh, "{\"app\":\"board\"}").unwrap();
    assert!(said.contains("ide") && said.to_lowercase().contains("board"), "{said}");
    assert!(matches!(&sh.screen, Screen::App(_, PApp::Ide)), "the IDE is in front: {}", match &sh.screen { Screen::App(_, p) => p.id().to_string(), Screen::Launcher => "launcher".into(), _ => "other".into() });
}

// KI-48266: the shell's own tool `open_site` (offered with nothing open) puts the Browser in front on an https/http address; the core's `open_site` calls it.
// To remove: delete this test, the `open_site` arm of `run_app_tool_call` and its entry in `open_app_tools`.
#[test]
fn the_shells_open_site_tool_is_offered_brings_the_browser_to_the_front_and_refuses_other_addresses() {
    let (mut sh, core) = rig("apptools-opensite");
    tick(&mut sh, 45);
    let listed = core.app_tools_fake().listed("root");
    let t = listed.iter().find(|t| t.name == "shell__open_site").expect("offered while nothing is open");
    assert!(t.ask);
    let call = |sh: &mut Shell, a: &str| sh.run_app_tool_call(&ToolCall { id: "x".into(), app: "shell".into(), tool: "open_site".into(), args: a.into() });
    assert!(call(&mut sh, "{}").is_err(), "an address is needed");
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "ftp://example.org/a", "https://a b.org"] {
        assert!(call(&mut sh, &format!("{{\"url\":\"{bad}\"}}")).is_err(), "{bad}");
        assert!(matches!(&sh.screen, Screen::Launcher), "{bad} opened nothing");
    }
    let said = call(&mut sh, "{\"url\":\"https://www.youtube.com/results?search_query=tamil+songs\"}").unwrap();
    assert!(said.contains("www.youtube.com"), "{said}");
    assert!(matches!(&sh.screen, Screen::App(_, PApp::Browser)), "the Browser is in front");
}
