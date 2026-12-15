//! FIREWALL, CALENDAR, RADIO, RUNS (the SDK version) and the full RUNS screen as real wasm tiles in the real web service (F-SDK-262, F-SDK-226, F-SDK-232, F-SDK-283,
//! F-SDK-329): each domain is answered by the SDK's made-up port kept on a thread of its own (`MemFirewall`, `MemCalendar`, `MemRadio`, `MemRunLog`), so the whole chain (the
//! tile's `Core*` port, the tile door, the capability check, the host's budgets, the domain file, the audit) is the real one and only the machine is made up. RUNS (the SDK
//! version) needs no made-up port: its `runs` domain is the real run store of the harness, the same the older tile reads.

use super::*;
use crate::webservice::tiledomain::scripted::MemDomain;
use crate::webservice::{tilecalendar, tilefirewall, tileradio, tilerunlog};
use iyakki_app_calendar::port::{days_from_civil, MemCalendar, Repeat};
use iyakki_ui_sdk::{
    firewall::{FwFacts, FwOutgoing, FwStatus, MemFirewall},
    radio::MemRadio,
    runlog::MemRunLog,
};

fn open(h: &H, ann: &str, tile: &str, w: i64, ht: i64) -> Value {
    runs_tile_named(h, ann, tile, json!({"width": w, "height": ht}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}))
}

fn seen(h: &H) -> Vec<(String, String)> {
    h.extras.domains.seen.lock().unwrap().clone()
}

fn busy_firewall() -> MemFirewall {
    MemFirewall::new(FwFacts {
        status: FwStatus::On,
        open_rules: 2,
        outgoing: Some(FwOutgoing { block_by_default: true, rules: 3, forwards: 1, port_forwards: 2 }),
        last_error: None,
        warnings: vec!["Port 22 is open to every network.".into()],
        blocked_recent: 7,
    })
}

#[test]
fn the_firewall_tile_reads_the_engine_through_the_firewall_domain_draws_the_words_and_the_audit_names_no_fact() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("firewall", MemDomain::new(busy_firewall, |p: &mut MemFirewall, _a, m, j| tilefirewall::call_on(p, m, j)));
    let v = open(&h, &ann, "firewall", 480, 480);
    let said = texts(&v).join(" ");
    for want in ["Open the rules", "Read again", "The firewall is ON", "Incoming: 2 rules allowed", "Port 22 is open", "7 connections blocked lately"] {
        assert!(said.contains(want), "{want} in {said}");
    }
    assert!(seen(&h).contains(&("firewall".into(), "facts".into())), "{:?}", seen(&h));
    // `s` asks for the rules page: the domain is told once and nothing else is changed
    press(&h, &ann, "firewall", 115);
    assert!(seen(&h).contains(&("firewall".into(), "open_rules".into())), "{:?}", seen(&h));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=firewall tool=firewall_facts") && lines.contains("tile.call tile=firewall tool=firewall_open_rules"), "{lines}");
    assert!(!lines.contains("Port 22"), "no fact in the audit: {lines}");
}

#[test]
fn a_machine_without_a_firewall_port_and_a_tile_without_the_capability_say_so_and_the_core_is_not_reached() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    let v = open(&h, &ann, "firewall", 480, 480);
    assert!(texts(&v).join(" ").contains("The firewall state is not available now."), "{:?}", texts(&v));
    h.extras.domains.serve("firewall", MemDomain::new(busy_firewall, |p: &mut MemFirewall, _a, m, j| tilefirewall::call_on(p, m, j)));
    h.svc.shared().tiles.register(TileDef { id: "firewall-nocap".into(), title: "Firewall".into(), wasm: Arc::new(iyakki_app_firewall::TILE_WASM.to_vec()), caps: vec!["dock".into()], width: 480, height: 480, pictures: vec![] });
    open(&h, &ann, "firewall-nocap", 480, 480);
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.denied tile=firewall-nocap tool=firewall_") && !lines.contains("tile.call tile=firewall-nocap"), "{lines}");
    assert!(!seen(&h).iter().any(|(d, _)| d == "firewall"), "the machine was not asked: {:?}", seen(&h));
}

fn today(h: i64, m: i64) -> i64 {
    days_from_civil(2026, 11, 26) * 86_400 + h * 3600 + m * 60
}

fn busy_calendar() -> MemCalendar {
    let mut c = MemCalendar::at(today(10, 15));
    c.put_event("Standup", today(9, 30), 15, false, Repeat::Daily, "", "user", Some(5));
    c.put_event("Dentist", today(16, 0), 45, false, Repeat::None, "", "assistant", None);
    c.put_alarm("Take medicine", 20, 0, 0x7f, "assistant");
    c
}

#[test]
fn the_calendar_tile_shows_the_month_and_the_days_plan_within_the_hosts_budgets_and_adds_an_event_through_the_calendar_domain() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("calendar", MemDomain::new(busy_calendar, |p: &mut MemCalendar, _a, m, j| tilecalendar::call_on(p, m, j)));
    let v = open(&h, &ann, "calendar", 720, 640);
    let t = texts(&v);
    assert!(t.iter().any(|x| x.starts_with("November")), "the month of the core's clock, drawn inside the host's budgets for the calendar: {t:?}");
    assert!(t.iter().any(|x| x == "Standup") && t.iter().any(|x| x == "Dentist"), "the day's plan from the core's calendar: {t:?}");
    let s = seen(&h);
    for m in ["now", "local", "events_in"] {
        assert!(s.contains(&("calendar".into(), m.into())), "{m} in {s:?}");
    }
    // N opens the form, a title is typed, Enter walks the fields and the last one saves through the core, which is told for its audit log
    press(&h, &ann, "calendar", 110);
    type_into(&h, &ann, "calendar", "Tile lunch");
    for _ in 0..7 {
        press(&h, &ann, "calendar", 13);
    }
    assert!(seen(&h).contains(&("calendar".into(), "add_event".into())), "{:?}", seen(&h));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=calendar tool=calendar_add_event") && !lines.contains("Tile lunch"), "the title is in no audit line: {lines}");
}

#[test]
fn the_radio_tile_loads_the_lists_through_the_radio_domain_and_a_station_is_started_after_the_hosts_check() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("radio", MemDomain::new(MemRadio::new, |p: &mut MemRadio, _a, m, j| tileradio::call_on(p, m, j)));
    let v = open(&h, &ann, "radio", 720, 560);
    let t = texts(&v);
    for want in ["Alpha", "Beta", "Alpha One"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    let s = seen(&h);
    for m in ["languages", "mine", "state"] {
        assert!(s.contains(&("radio".into(), m.into())), "{m} in {s:?}");
    }
    press(&h, &ann, "radio", 13);
    let s = seen(&h);
    let (allow, play) = (s.iter().position(|x| x == &("radio".to_string(), "allows_host".to_string())), s.iter().position(|x| x == &("radio".to_string(), "play".to_string())));
    assert!(allow.is_some() && play.is_some() && allow < play, "the host check comes before the play: {s:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=radio tool=radio_play") && !lines.contains("alpha.example.org"), "no address in the audit: {lines}");
}

/// A run that waits for the person's question, opened (Enter on the first row) and with the question showing.
fn run_waiting(h: &H, tok: &str, prompt: &str, last: &str) -> Value {
    h.script.turns.lock().unwrap().push_back(call_turn("web_fetch"));
    h.script.turns.lock().unwrap().push_back(final_turn(last));
    let (s, v, _) = h.call("POST", "/api/v1/chat/runs", Some(tok), Some(json!({"prompt": prompt})));
    assert_eq!(s, 200, "{v}");
    v
}

const TICK: fn() -> Value = || json!({"events": [{"type": "tick", "dt_ms": 3000}]});

fn fetches(h: &H) -> usize {
    h.executed.lock().unwrap().iter().filter(|n| *n == "web_fetch").count()
}

// Ported from the older web tile's tests (F-SDK-7901): the checks are the same (own runs only, one answer, a no is a no, stop only your own), driven by the keys the SDK tile has
// (Enter opens the chosen run, Tab walks Back, Refresh, Stop, Approve, Deny, Enter presses).
#[test]
fn the_runs_tile_lists_the_persons_own_runs_opens_one_and_cannot_reach_anyone_elses() {
    let h = harness("agent-api", |_| {});
    let (ann, bob) = (h.ann(), h.login("bob", "bob-password-1"));
    let (_, list, _) = h.call("GET", "/api/v1/tiles", Some(&ann), None);
    assert!(list["tiles"].as_array().unwrap().iter().any(|t| t["id"] == "runs" && t["title"] == "Runs"), "{list}");
    assert!(!list["tiles"].as_array().unwrap().iter().any(|t| t["id"] == "runs-sdk"), "one RUNS tile: {list}");
    let first = open(&h, &ann, "runs", 480, 480);
    assert!(texts(&first).contains(&"No runs yet.".to_string()), "{:?}", texts(&first));
    h.script.turns.lock().unwrap().push_back(final_turn("the answer is four"));
    let (s, v, _) = h.call("POST", "/api/v1/chat/runs", Some(&ann), Some(json!({"prompt": "what is two and two"})));
    assert_eq!(s, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        let (_, g, _) = h.call("GET", &format!("/api/v1/chat/runs/{id}"), Some(&ann), None);
        if g["status"] != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.contains("what is two and two")));
    assert!(texts(&v).iter().any(|t| t.contains("what is two and two")), "{:?}", texts(&v));
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t == "answer: the answer is four"));
    assert!(texts(&v).iter().any(|t| t == "answer: the answer is four"), "{:?}", texts(&v));
    // bob's tile is his own and sees none of it, and Enter on it opens nothing
    open(&h, &bob, "runs", 480, 480);
    let b = press(&h, &bob, "runs", 13);
    assert!(texts(&b).contains(&"No runs yet.".to_string()) && !texts(&b).iter().any(|t| t.contains("two and two")), "{:?}", texts(&b));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call") && lines.contains("tool=runs_list") && lines.contains("tool=runs_get"), "{lines}");
    assert!(!lines.contains("two and two") && !lines.contains("four"), "{lines}");
}

#[test]
fn the_runs_tile_shows_a_waiting_question_and_the_persons_own_press_answers_it_once_and_nobody_elses() {
    let h = harness("agent-api", |_| {});
    let (ann, bob) = (h.ann(), h.login("bob", "bob-password-1"));
    open(&h, &ann, "runs", 480, 480);
    run_waiting(&h, &ann, "fetch the page", "fetched it");
    wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.contains("fetch the page")));
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.starts_with("asks: ")));
    assert!(texts(&v).contains(&"Approve".to_string()) && texts(&v).contains(&"Deny".to_string()), "{:?}", texts(&v));
    for c in ['a', 'y', 'd', 'n'] {
        press(&h, &ann, "runs", c as i64);
    }
    assert_eq!(fetches(&h), 0, "nothing runs before the person's own press");
    // another person's tile has no such question and cannot answer this one, whatever keys it gets
    open(&h, &bob, "runs", 480, 480);
    let mut b = Value::Null;
    for k in [13, 9, 9, 9, 9, 13] {
        b = press(&h, &bob, "runs", k);
    }
    assert!(!texts(&b).iter().any(|t| t.starts_with("asks: ")), "{:?}", texts(&b));
    assert_eq!(fetches(&h), 0);
    // ann walks to Approve and presses it: the tool runs once and the run ends with its answer
    for _ in 0..4 {
        press(&h, &ann, "runs", 9);
    }
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).contains(&"answer: fetched it".to_string()));
    assert!(texts(&v).contains(&"answer: fetched it".to_string()), "{:?}", texts(&v));
    assert_eq!(fetches(&h), 1, "the tool ran once");
    assert!(!texts(&v).contains(&"Approve".to_string()), "the question is gone: no buttons");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.decide tile=runs") && lines.contains("tool=web_fetch verdict=approve") && lines.contains("tile.call tile=runs tool=runs_decide"), "{lines}");
}

#[test]
fn the_runs_tile_stops_the_persons_own_run_on_their_press_and_nobody_elses() {
    let h = harness("agent-api", |_| {});
    let (ann, bob) = (h.ann(), h.login("bob", "bob-password-1"));
    open(&h, &ann, "runs", 480, 480);
    let v = run_waiting(&h, &ann, "a long job", "never reached");
    let id = v["id"].as_str().unwrap().to_string();
    wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.contains("a long job")));
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).contains(&"Stop".to_string()));
    assert!(texts(&v).contains(&"Stop".to_string()), "{:?}", texts(&v));
    // another person cannot stop it
    let (st, _, _) = h.call("POST", &format!("/api/v1/chat/runs/{id}/stop"), Some(&bob), None);
    assert_ne!(st, 200);
    // Tab, Tab, Tab: Back, Refresh, Stop; Enter presses it
    for _ in 0..3 {
        press(&h, &ann, "runs", 9);
    }
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.starts_with("stopped")));
    assert!(texts(&v).iter().any(|t| t.starts_with("stopped")) && !texts(&v).contains(&"Stop".to_string()), "{:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=runs tool=runs_stop"), "{lines}");
}

#[test]
fn a_press_on_deny_refuses_the_call_and_the_run_goes_on_without_it() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    open(&h, &ann, "runs", 480, 480);
    run_waiting(&h, &ann, "fetch the other page", "without it");
    wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.contains("fetch the other page")));
    press(&h, &ann, "runs", 13);
    wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).iter().any(|t| t.starts_with("asks: ")));
    for _ in 0..5 {
        press(&h, &ann, "runs", 9);
    }
    press(&h, &ann, "runs", 13);
    let v = wait_tile(&h, &ann, "runs", TICK(), |v| texts(v).contains(&"answer: without it".to_string()));
    assert!(texts(&v).contains(&"answer: without it".to_string()), "{:?}", texts(&v));
    assert_eq!(fetches(&h), 0, "a no is a no");
    assert!(h.accounts.lines().join("\n").contains("verdict=deny"));
}

#[test]
fn the_full_runs_tile_reads_the_record_and_the_jobs_through_the_runlog_domain_and_the_page_keys_reach_it() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("runlog", MemDomain::new(MemRunLog::demo, |p: &mut MemRunLog, _a, m, j| tilerunlog::call_on(p, m, j)));
    let v = open(&h, &ann, "runlog", 720, 560);
    let t = texts(&v);
    for want in ["Runs", "Jobs", "Tidy the notes folder", "I left the files alone."] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    let s = seen(&h);
    for m in ["list", "load"] {
        assert!(s.contains(&("runlog".into(), m.into())), "{m} in {s:?}");
    }
    // the page keys (0x106, 0x107) and `j` for the jobs
    press(&h, &ann, "runlog", 0x107);
    press(&h, &ann, "runlog", 0x106);
    let v = press(&h, &ann, "runlog", 106);
    assert!(seen(&h).contains(&("runlog".into(), "jobs".into())), "{:?}", seen(&h));
    assert!(texts(&v).iter().any(|x| x.contains("Build the docs")), "{:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=runlog tool=runlog_list") && !lines.contains("Tidy the notes"), "no run text in the audit: {lines}");
}

#[test]
fn a_machine_without_a_runlog_port_refuses_in_words_the_full_runs_tile_shows_nothing_of_a_record() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    let v = open(&h, &ann, "runlog", 720, 560);
    assert!(!texts(&v).iter().any(|x| x.contains("Tidy the notes folder")), "{:?}", texts(&v));
    assert!(texts(&v).join(" ").contains("does not serve the runlog page"), "the refusal is said in words: {:?}", texts(&v));
}

#[test]
fn the_new_tiles_are_listed_with_exactly_the_capabilities_their_apps_ask_for_and_the_committed_wasm_is_the_recorded_build() {
    let all = tiles::builtin();
    for (id, app, recorded) in [
        ("firewall", include_str!("../../../iyakki-app-firewall/app.toml"), include_str!("../../../iyakki-app-firewall/tile.wasm.sha256")),
        ("calendar", include_str!("../../../iyakki-app-calendar/app.toml"), include_str!("../../../iyakki-app-calendar/tile.wasm.sha256")),
        ("radio", include_str!("../../../iyakki-app-radio/app.toml"), include_str!("../../../iyakki-app-radio/tile.wasm.sha256")),
        ("runs", include_str!("../../../iyakki-app-runs/app.toml"), include_str!("../../../iyakki-app-runs/tile.wasm.sha256")),
        ("runlog", include_str!("../../../iyakki-app-runlog/app.toml"), include_str!("../../../iyakki-app-runlog/tile.wasm.sha256")),
    ] {
        let def = all.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("no tile {id}"));
        let line = app.lines().find(|l| l.starts_with("tile_caps")).expect("tile_caps");
        let from_app: Vec<&str> = line.split('[').nth(1).unwrap().trim_end_matches(']').split(',').map(|c| c.trim().trim_matches('"')).collect();
        assert_eq!(def.caps, from_app, "{id}");
        assert_eq!(crate::ocipush::sha256_hex(&def.wasm), recorded.split_whitespace().next().unwrap(), "{id}");
        assert!(def.wasm.starts_with(b"\0asm") && def.wasm.len() > 100_000, "a real wasm module: {id}");
    }
    assert_eq!(all.iter().find(|d| d.id == "runlog").unwrap().caps, vec!["runlog", "clipboard", "dock"]);
    assert!(all.iter().all(|d| d.id != "runs-sdk"), "RUNS is one tile: the SDK one under the id `runs`");
}

#[test]
fn the_heavy_tiles_get_the_budgets_a_month_view_needs_and_the_others_keep_the_default() {
    let host = tiles::TileHost::new(tiles::builtin());
    let (heavy, light) = (host.budgets_for("calendar"), host.budgets_for("usage"));
    assert!(heavy.frame_fuel >= tilecalendar::BUDGET_FUEL && heavy.max_host_calls >= tilecalendar::BUDGET_HOST_CALLS && heavy.wall >= std::time::Duration::from_secs(5));
    assert!(light.frame_fuel < tilecalendar::BUDGET_FUEL && light.max_host_calls < tilecalendar::BUDGET_HOST_CALLS, "an ordinary tile is not given the big budgets");
    for id in ["radio", "runlog"] {
        assert_eq!(host.budgets_for(id).frame_fuel, heavy.frame_fuel, "{id}");
    }
}

// F-SDK-3800, the page side: the service reads the open requests of a tile's frame, keeps the ones the person's policy allows and that name a tile of this service, and hands
// them to the page in the answer as `open` (the page opens the tile). The tile's own audit line (`firewall.tile.open_settings`) stays the core's.
#[test]
fn the_page_is_told_to_open_only_apps_the_person_may_open_and_that_have_a_tile_here() {
    use iyakki_sec::policy::App;
    use iyakki_tile_abi::{DisplayList, Op};
    let mut l = DisplayList::new();
    l.push(Op::Open { app: "settings".into(), item: "tab:firewall".into() });
    l.push(Op::Open { app: "users".into(), item: String::new() });
    l.push(Op::Open { app: "nonsense".into(), item: String::new() });
    l.push(Op::Open { app: "settings".into(), item: "tab:firewall".into() });
    let tiles = ["settings", "users", "firewall"];
    let may = |a: App| a == App::Settings;
    let got = tiles::open_requests(&l, &tiles, &may);
    assert_eq!(got, [json!({"app": "settings", "item": "tab:firewall"})], "a repeat is told once; an app the person may not open, one with no tile and a word that is no app are dropped");
    assert!(tiles::open_requests(&DisplayList::new(), &tiles, &may).is_empty());
}

#[test]
fn open_the_rules_in_the_browser_tile_asks_the_page_to_open_settings_once_over_a_real_tls_socket() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("firewall", MemDomain::new(busy_firewall, |p: &mut MemFirewall, _a, m, j| tilefirewall::call_on(p, m, j)));
    let v = open(&h, &ann, "firewall", 480, 480);
    assert!(v.get("open").is_none(), "nothing is asked before a press: {v}");
    // the press goes over the real socket (the certificate pinned), not through the in-process handler
    let port = h.svc.local_addr().port();
    let fp = h.svc.fingerprint().to_string();
    let hd = vec![("Authorization".to_string(), format!("Bearer {ann}")), ("Content-Type".to_string(), "application/json".to_string())];
    let body = json!({"events": [{"type": "key", "code": 115, "mods": 0, "down": true}]}).to_string();
    let r = crate::devmode::client::https("127.0.0.1", port, Some(&fp), "POST", "/api/v1/tiles/firewall/events", &hd, body.as_bytes(), Duration::from_secs(15)).expect("answer");
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["open"], json!([{"app": "settings", "item": "tab:firewall"}]), "{}", r.json());
    // the core was told too (the audit line is written inside the call) and the request is not repeated by the next heartbeat
    assert!(seen(&h).contains(&("firewall".into(), "open_rules".into())), "{:?}", seen(&h));
    let v = runs_tile_named(&h, &ann, "firewall", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    assert!(v.get("open").is_none(), "{v}");
}
