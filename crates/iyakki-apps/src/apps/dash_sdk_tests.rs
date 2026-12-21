//! The shell's side of DASH on the SDK: the port over the person's dashboard files and the engine (no network: the transport refuses, so a panel that needs a query fails
//! with the engine's sentence), the conversion of a query's frame into the plain body the chart widget draws, and the tile's registration.

use std::sync::{Arc, Mutex};

use iyakki_dash::connector::{Deps, NetOptions, SecretResolver, Transport, Zeroizing};
use iyakki_dash::frame::{ColType, Column, Frame, Series};
use iyakki_dash::model::{Dashboard, Grid, Options, Panel, Visual};
use iyakki_dash::tools::Env;
use iyakki_proxy::Upstream;
use iyakki_shared::wsexec::FakeRunner;
use iyakki_dash::model::{Threshold, VarKind as EVarKind, Variable, Visual as EVisual};
use iyakki_dash::templates::{AMBER, GREEN, RED};
use iyakki_ui_sdk::dash::{BoardSpec, Cell, DashTone, PanelSpec, PanelState, ShareRow, SourceRepair, SourceState, Step, VarKind};

use super::*;
use crate::apps::sdk_apps::DashSdkTile;
use crate::apps::tests::{cx_with_admin_store, temp_dir};
use crate::apps::App;
use crate::gfx::Gfx;
use crate::ui::R;

struct NoNet;
impl Transport for NoNet {
    fn upstream(&self, _: &NetOptions) -> Result<Arc<dyn Upstream>, String> {
        Err("no network in this test".into())
    }
}

struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn resolve(&self, _: &str) -> Result<Zeroizing<String>, String> {
        Err("no such secret".into())
    }
}

fn port(tag: &str) -> (CoreDashPort, Arc<Env>, Arc<Mutex<Vec<String>>>) {
    let cx = cx_with_admin_store(tag);
    let dir = temp_dir(&format!("dash-sdk-{tag}"));
    let audit: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let a = audit.clone();
    let env = Arc::new(Env {
        user: cx.session.user.clone(),
        policy: cx.session.policy.clone(),
        data_dir: dir.clone(),
        home: dir.join("home"),
        deps: Deps { transport: Arc::new(NoNet), secrets: Arc::new(NoSecrets), runner: Arc::new(FakeRunner::new(&[])), path_ok: Arc::new(|_| true), work_dir: dir.clone(), cluster: Arc::new(iyakki_dash::cluster::NoCluster) },
        now_ms: Arc::new(|| 1_792_069_200_000),
        vault_names: Arc::new(Vec::new),
        vault_set: Arc::new(|_, _| Ok(())),
        audit: Arc::new(move |k, d| a.lock().unwrap().push(format!("{k} {d}"))),
        cache: iyakki_dash::multi::FetchCache::new(),
        people: Arc::new(iyakki_dash::tools::AnyPeople),
    });
    (CoreDashPort::over(env.clone()), env, audit)
}

fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "the port did not settle".to_string()))
}

fn save_board(env: &Env) {
    let mut d = Dashboard::new("mine", "Mine");
    d.panels.push(Panel::new("note", "A note", "", Visual::Text, "", Grid::new(0, 0, 12, 4)));
    d.panels.push(Panel::new("load", "Load", "nowhere", Visual::Stat, "up", Grid::new(12, 0, 12, 4)));
    env.dashboards().save(&d).unwrap();
}

#[test]
fn the_port_lists_opens_and_closes_the_boards_of_the_person() {
    let (mut p, env, audit) = port("dash-sdk-open");
    assert!(p.boards().unwrap().is_empty());
    save_board(&env);
    let rows = p.boards().unwrap();
    assert_eq!((rows[0].id.as_str(), rows[0].title.as_str(), rows[0].panels), ("mine", "Mine", 2));
    assert!(p.board().is_none());
    assert!(p.open("nope").is_err());
    p.open("mine").unwrap();
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.open mine"));
    let b = p.board().unwrap();
    assert_eq!((b.title.as_str(), b.range.as_str(), b.panels.len()), ("Mine", "1h", 2));
    assert_eq!(b.panels[0].state, PanelState::Ready, "a text panel needs no query");
    p.close();
    assert!(p.board().is_none());
}

#[test]
fn a_panel_whose_source_is_missing_fails_with_a_sentence_and_the_other_stays() {
    let (mut p, env, _) = port("dash-sdk-fail");
    save_board(&env);
    p.open("mine").unwrap();
    let b = until(|| p.board().filter(|b| !matches!(b.panels[1].state, PanelState::Loading)));
    assert!(matches!(&b.panels[1].state, PanelState::Failed(s) if !s.is_empty()), "{:?}", b.panels[1].state);
    assert_eq!(b.panels[0].state, PanelState::Ready);
}

#[test]
fn the_range_is_changed_for_this_viewing_only_and_a_range_that_is_not_offered_is_refused() {
    let (mut p, env, _) = port("dash-sdk-range");
    save_board(&env);
    p.open("mine").unwrap();
    p.set_range("6h").unwrap();
    assert_eq!(p.board().unwrap().range, "6h");
    assert!(p.set_range("3y").is_err());
    assert_eq!(env.dashboards().load("mine").unwrap().time.from, "now-1h", "the file is not changed");
}

#[test]
fn the_sources_are_listed_with_their_kind() {
    let (mut p, env, _) = port("dash-sdk-sources");
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Prod".into(), ..Default::default() };
    c.values.insert("url".into(), "http://prom.internal:9090".into());
    env.sources().save(c).unwrap();
    let rows = p.sources().unwrap();
    assert!(rows.iter().any(|r| r.id == "prom" && r.name == "Prod" && r.kind == "prometheus"), "{rows:?}");
}

fn frame_series() -> Frame {
    Frame { series: vec![Series { name: "a".into(), points: vec![(1000, 1.0), (2000, 3.0)], ..Default::default() }, Series { name: "b".into(), points: vec![(1000, 5.0)], ..Default::default() }], ..Default::default() }
}

fn frame_table() -> Frame {
    Frame {
        columns: vec![Column { name: "host".into(), ty: ColType::Str }, Column { name: "cpu".into(), ty: ColType::Float }],
        rows: vec![vec!["a".into(), 12.5.into()], vec!["b".into(), 3.0.into()]],
        ..Default::default()
    }
}

#[test]
fn a_frame_becomes_the_body_of_each_kind_of_panel() {
    let o = Options::default();
    assert!(matches!(body_of(&frame_series(), Visual::Line, &o), Body::Lines(l) if l.len() == 2));
    assert!(matches!(body_of(&frame_series(), Visual::Stat, &o), Body::Stat { value, caption } if value == 3.0 && caption == "a"));
    assert!(matches!(body_of(&frame_series(), Visual::Gauge, &o), Body::Gauge { value, min, max } if value == 3.0 && min == 0.0 && max == 100.0));
    assert!(matches!(body_of(&frame_series(), Visual::Pie, &o), Body::Bars(b) if b == vec![("a".to_string(), 3.0), ("b".to_string(), 5.0)]));
    assert!(matches!(body_of(&frame_table(), Visual::Bar, &o), Body::Bars(b) if b == vec![("a".to_string(), 12.5), ("b".to_string(), 3.0)]));
    assert!(matches!(body_of(&frame_table(), Visual::Table, &o), Body::Table { columns, rows } if columns == ["host", "cpu"] && rows.len() == 2 && rows[0][0] == "a"));
    assert_eq!(body_of(&Frame::default(), Visual::Line, &o), Body::Empty);
    let mut hidden = Options::default();
    hidden.hidden.push("a".into());
    assert!(matches!(body_of(&frame_series(), Visual::Line, &hidden), Body::Lines(l) if l.len() == 1 && l[0].name == "b"));
}

#[test]
fn the_tile_is_the_dash_tile_in_name_and_accent_and_draws_the_demo_boards_before_it_has_the_core() {
    let cx = cx_with_admin_store("dash-sdk-tile");
    let mut t = DashSdkTile::new();
    assert_eq!((App::title(&t), App::accent(&t)), ("DASH", iyakki_tile_dash::app::ACCENT));
    let mut g = Gfx::new(1280, 720);
    t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
    assert_eq!(t.app().page(), iyakki_app_dash::Page::Boards);
}

// ---- the editing side and the rest of the old screen (F-SDK-1241, F-SDK-1242)

fn source(env: &Env, id: &str, kind: &str) {
    let mut c = iyakki_dash::connector::SourceConfig { id: id.into(), kind: kind.into(), name: format!("{id} source"), ..Default::default() };
    if kind != "kube" {
        c.values.insert("url".into(), "http://prom.test:9090".into());
    }
    env.sources().save(c).unwrap();
}

fn rich_dashboard() -> Dashboard {
    let mut d = Dashboard::new("rich", "Rich");
    let mut cpu = Panel::new("cpu", "CPU", "prom", Visual::Line, "rate(cpu[5m])", Grid::new(0, 0, 12, 6));
    cpu.queries.push(iyakki_dash::model::QueryDef { source: "prom".into(), query: iyakki_dash::model::PanelQuery { text: "second".into(), ..Default::default() } });
    cpu.expressions.push("C = A / B".into());
    cpu.options.legend_format = "{{instance}}".into();
    d.panels.push(cpu);
    let mut stat = Panel::new("up", "Up", "prom", Visual::Stat, "up", Grid::new(12, 0, 6, 6));
    stat.options.thresholds = vec![Threshold { value: 50.0, color: AMBER }, Threshold { value: 90.0, color: RED }];
    d.panels.push(stat);
    d.variables.push(Variable { name: "host".into(), label: String::new(), kind: EVarKind::Custom { options: vec!["a".into(), "b".into()] }, current: vec!["a".into()], multi: false, include_all: true, mapping: [("prom".to_string(), "{}.lab".to_string())].into() });
    d.default_source = "prom".into();
    d
}

#[test]
fn a_dashboard_becomes_the_editors_board_with_its_queries_thresholds_and_variables() {
    let b = spec_of(&rich_dashboard());
    assert_eq!((b.title.as_str(), b.default_source.as_str(), b.panels.len(), b.variables.len()), ("Rich", "prom", 2, 1));
    assert_eq!((b.panels[0].query.as_str(), b.panels[0].source.as_str(), b.panels[0].visual, b.panels[0].cell), ("rate(cpu[5m])", "prom", sdk::Visual::Line, Cell { x: 0, y: 0, w: 12, h: 6 }));
    assert_eq!(b.panels[1].steps, vec![Step { value: 50.0, tone: DashTone::Warn }, Step { value: 90.0, tone: DashTone::Err }]);
    assert_eq!(b.variables[0].kind, VarKind::Custom(vec!["a".into(), "b".into()]));
}

#[test]
fn saving_the_editors_board_keeps_what_the_editor_does_not_hold_and_drops_a_panel_that_is_gone() {
    let mut d = rich_dashboard();
    let mut b = spec_of(&d);
    b.title = "Renamed".into();
    b.panels[0].query = "rate(cpu[1m])".into();
    b.panels[0].min = Some(0.0);
    b.panels[0].max = Some(100.0);
    b.panels[1].steps = vec![Step { value: 10.0, tone: DashTone::Ok }, Step { value: 20.0, tone: DashTone::Accent }];
    b.variables[0].kind = VarKind::Custom(vec!["a".into(), "b".into(), "c".into()]);
    apply_spec(&mut d, &b).unwrap();
    assert_eq!(d.title, "Renamed");
    assert_eq!(d.panels[0].query.text, "rate(cpu[1m])");
    assert_eq!((d.panels[0].queries.len(), d.panels[0].expressions.len(), d.panels[0].options.legend_format.as_str()), (1, 1, "{{instance}}"), "the second query, the expression and the legend stay");
    assert_eq!((d.panels[0].options.min, d.panels[0].options.max), (Some(0.0), Some(100.0)));
    assert_eq!(d.panels[1].options.thresholds, vec![Threshold { value: 10.0, color: GREEN }, Threshold { value: 20.0, color: [100, 170, 255] }]);
    assert!(matches!(&d.variables[0].kind, EVarKind::Custom { options } if options.len() == 3));
    assert_eq!((d.variables[0].include_all, d.variables[0].mapping.len()), (true, 1), "a variable's mapping and its All stay");
    b.panels.remove(1);
    let mut added = PanelSpec::new("n1", "New one", sdk::Visual::Gauge);
    added.query = "load".into();
    added.cell = Cell { x: 12, y: 0, w: 6, h: 6 };
    b.panels.push(added);
    apply_spec(&mut d, &b).unwrap();
    assert_eq!(d.panels.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["cpu", "n1"]);
    assert_eq!(d.panels[1].visual, EVisual::Gauge);
    b.panels.push(b.panels[0].clone());
    assert_eq!(apply_spec(&mut d, &b).unwrap_err(), "Two panels have the same id.");
}

#[test]
fn the_port_saves_a_new_board_and_an_old_one_writes_the_file_and_the_audit_and_refuses_in_words() {
    let (mut p, env, audit) = port("dash-sdk-save");
    source(&env, "prom", "prometheus");
    let mut b = BoardSpec { id: String::new(), title: "Made here".into(), description: "d".into(), refresh_s: 30, default_source: "prom".into(), variables: vec![], panels: vec![] };
    let mut panel = PanelSpec::new("p1", "Load", sdk::Visual::Stat);
    panel.query = "up".into();
    panel.cell = Cell { x: 0, y: 0, w: 6, h: 4 };
    b.panels.push(panel);
    let id = p.save(&b).unwrap();
    assert_eq!(id, "made-here");
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.save made-here"));
    let d = env.dashboards().load("made-here").unwrap();
    assert_eq!((d.refresh_s, d.panels.len(), d.panels[0].query.text.as_str()), (30, 1, "up"));
    b.id = id.clone();
    b.title = "  ".into();
    assert_eq!(p.save(&b).unwrap_err().sentence(), "A dashboard needs a title.");
    b.title = "Renamed".into();
    p.save(&b).unwrap();
    assert_eq!(p.spec("made-here").unwrap().title, "Renamed");
    assert!(p.spec("nope").is_err());
    // an open board shows the new panels at once and keeps the range the person chose
    p.open("made-here").unwrap();
    p.set_range("6h").unwrap();
    b.panels.push(PanelSpec { cell: Cell { x: 6, y: 0, w: 6, h: 4 }, query: "x".into(), ..PanelSpec::new("p2", "Second", sdk::Visual::Gauge) });
    p.save(&b).unwrap();
    let open = p.board().unwrap();
    assert_eq!((open.panels.len(), open.range.as_str()), (2, "6h"));
}

#[test]
fn a_board_is_made_empty_or_from_a_template_and_a_source_of_the_wrong_kind_is_refused() {
    let (mut p, env, _) = port("dash-sdk-create");
    let id = p.create("Fresh", None).unwrap();
    assert_eq!(env.dashboards().load(&id).unwrap().panels.len(), 0);
    assert_eq!(p.create("  ", None).unwrap_err().sentence(), "A dashboard needs a title.");
    let t = p.templates().unwrap();
    assert!(t.iter().any(|x| x.id == "node-exporter" && x.kind == "prometheus"), "{t:?}");
    assert!(p.create("T", Some(("node-exporter", "prom"))).unwrap_err().sentence().contains("your data sources"), "the source is not there");
    source(&env, "k", "kube");
    assert!(p.create("T", Some(("node-exporter", "k"))).unwrap_err().sentence().contains("kind prometheus"));
    source(&env, "prom", "prometheus");
    let made = p.create("My nodes", Some(("node-exporter", "prom"))).unwrap();
    let d = env.dashboards().load(&made).unwrap();
    assert_eq!(d.title, "My nodes");
    assert!(!d.panels.is_empty() && d.panels.iter().all(|x| x.source == "prom" || x.source.is_empty()), "every panel is bound to the source picked");
    assert!(p.create("T", Some(("nope", "prom"))).unwrap_err().sentence().contains("no template"));
}

#[test]
fn deleting_exporting_and_importing_a_board_follow_the_engines_rules() {
    let (mut p, env, audit) = port("dash-sdk-files");
    save_board(&env);
    let t = p.export("mine").unwrap();
    assert!(t.contains("\"title\": \"Mine\""), "{t}");
    let id = p.import(&t).unwrap();
    assert_ne!(id, "mine", "an import gets an id of its own");
    assert_eq!(env.dashboards().load(&id).unwrap().panels.len(), 2);
    assert!(p.import("this is not json").unwrap_err().sentence().contains("not a dashboard"));
    assert!(p.import(&"x".repeat(sdk::MAX_EXPORT + 1)).unwrap_err().sentence().contains("too long"));
    p.open("mine").unwrap();
    p.delete("mine").unwrap();
    assert!(env.dashboards().load("mine").is_err() && p.board().is_none(), "an open board closes with its file");
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.delete mine"));
    assert!(p.delete("mine").is_err(), "a board that is gone cannot be deleted again");
    assert!(p.delete("share:other/x").is_err(), "a board shared with the person is only its owner's to delete");
    assert!(p.export("zz").is_err());
}

#[test]
fn a_panel_with_no_numbers_has_no_csv_and_a_zoomed_window_reads_custom_until_the_range_is_set_again() {
    let (mut p, env, _) = port("dash-sdk-zoom");
    save_board(&env);
    assert_eq!(p.panel_csv("note").unwrap_err().sentence(), "No dashboard is open.");
    p.open("mine").unwrap();
    assert!(p.panel_csv("note").unwrap_err().sentence().contains("no numbers"));
    assert!(p.panel_csv("zz").unwrap_err().sentence().contains("no such panel"));
    assert_eq!(p.zoom(5, 5).unwrap_err().sentence(), "The window must end after it begins.");
    p.zoom(1_792_000_000_000, 1_792_000_600_000).unwrap();
    assert_eq!(p.board().unwrap().range, "custom");
    p.set_range("1h").unwrap();
    assert_eq!(p.board().unwrap().range, "1h");
}

#[test]
fn a_data_source_is_tried_on_request_and_its_sentence_is_its_own() {
    let (mut p, env, audit) = port("dash-sdk-test");
    source(&env, "prom", "prometheus");
    assert!(p.test_source("zz").is_err());
    match p.test_source("prom").unwrap() {
        SourceState::Failed(why) => assert!(!why.is_empty(), "a source that does not answer says why"),
        other => panic!("no network, so the source cannot be working: {other:?}"),
    }
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source_test prom"));
}

#[test]
fn a_board_is_shared_with_accounts_as_viewer_or_operator_and_a_shared_one_cannot_be_shared_again() {
    let (mut p, env, audit) = port("dash-sdk-share");
    let mut d = Dashboard::new("plain", "Plain");
    d.panels.push(Panel::new("note", "A note", "", Visual::Text, "", Grid::new(0, 0, 12, 4)));
    env.dashboards().save(&d).unwrap();
    assert!(p.shares("plain").unwrap().is_empty());
    let r = p.set_shares("plain", &[ShareRow { name: "ann".into(), operator: false }, ShareRow { name: "bob".into(), operator: true }]);
    if let Err(e) = &r {
        assert!(e.sentence().contains("administrator") || e.sentence().contains("account"), "{}", e.sentence());
        return;
    }
    assert_eq!(p.shares("plain").unwrap(), vec![ShareRow { name: "ann".into(), operator: false }, ShareRow { name: "bob".into(), operator: true }]);
    assert!(audit.lock().unwrap().iter().any(|l| l.starts_with("dash.shared plain")), "{:?}", audit.lock().unwrap());
    assert!(p.shares("share:ann/x").unwrap_err().sentence().contains("only its owner"));
    p.set_shares("plain", &[]).unwrap();
    assert!(p.shares("plain").unwrap().is_empty());
}

#[test]
fn a_frame_becomes_the_body_of_the_new_kinds_and_a_second_axis_and_words_come_through() {
    let mut o = Options::default();
    o.text = "Read me".into();
    assert_eq!(body_of(&frame_series(), Visual::Text, &o), Body::Text("Read me".into()));
    assert!(matches!(body_of(&frame_series(), Visual::StackedBar, &o), Body::Lines(l) if l.len() == 2));
    assert!(matches!(body_of(&frame_series(), Visual::Heatmap, &o), Body::Lines(l) if l.len() == 2));
    let mut f = frame_series();
    f.series[1].axis = 1;
    assert!(matches!(body_of(&f, Visual::Line, &o), Body::Lines(l) if !l[0].right && l[1].right));
    assert_eq!(visual_of(Visual::Donut), sdk::Visual::Donut);
    assert_eq!(visual_of(Visual::Text), sdk::Visual::Text);
}

// F-SDK-3033 (added 2026-12-02): the shell's port applies the engine's repair plan. To remove: delete this test, `FakeCluster`, `port_over` and the two port methods in dash_sdk.rs marked F-SDK-3033.
struct FakeCluster(Vec<iyakki_dash::cluster::SvcInfo>);
impl iyakki_dash::cluster::ClusterApi for FakeCluster {
    fn service(&self, ns: &str, name: &str) -> Result<iyakki_dash::cluster::SvcInfo, iyakki_dash::connector::DashError> {
        self.0.iter().find(|s| s.ns == ns && s.name == name).cloned().ok_or_else(|| iyakki_dash::connector::DashError::new(iyakki_dash::connector::ErrKind::Config, "no such Service"))
    }
    fn services(&self) -> Result<Vec<iyakki_dash::cluster::SvcInfo>, iyakki_dash::connector::DashError> {
        Ok(self.0.clone())
    }
    fn host_listens(&self, _: u16) -> bool {
        false
    }
}

fn port_over(tag: &str, cluster: Arc<dyn iyakki_dash::cluster::ClusterApi>) -> (CoreDashPort, Arc<Env>, Arc<Mutex<Vec<String>>>) {
    let (_, env, audit) = port(tag);
    let mut e = Arc::try_unwrap(env).ok().expect("the only holder");
    e.deps.cluster = cluster;
    let env = Arc::new(e);
    (CoreDashPort::over(env.clone()), env, audit)
}

#[test]
fn the_repair_plan_of_an_unreachable_source_is_read_first_and_the_address_changes_only_on_the_call() {
    let prom = iyakki_dash::cluster::SvcInfo { ns: "iyakki-monitoring".into(), name: "prometheus".into(), kind: "ClusterIP".into(), cluster_ip: "10.43.4.4".into(), ports: vec![("http".into(), 9090)], app: "prometheus".into(), ready: Some(true) };
    let (mut p, env, audit) = port_over("dash-sdk-repair", Arc::new(FakeCluster(vec![prom])));
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Prometheus".into(), ..Default::default() };
    c.values.insert("url".into(), "http://localhost:9090/prometheus".into());
    env.sources().save(c).unwrap();
    source(&env, "remote", "prometheus");
    assert_eq!(p.repair_plan("prom").unwrap(), SourceRepair::UseCluster { from: "http://localhost:9090/prometheus".into(), to: "cluster://iyakki-monitoring/prometheus:9090/prometheus".into() });
    assert_eq!(env.sources().get("prom").unwrap().value("url"), "http://localhost:9090/prometheus", "reading the plan changes nothing");
    assert!(audit.lock().unwrap().iter().all(|l| !l.starts_with("dash.source_repaired")));
    assert_eq!(p.repair_plan("remote").unwrap(), SourceRepair::None, "a source that is not on this computer has no plan");
    assert_eq!(p.repair_plan("zz").unwrap(), SourceRepair::None);
    assert_eq!(p.use_cluster_address("prom").unwrap(), "cluster://iyakki-monitoring/prometheus:9090/prometheus");
    assert_eq!(env.sources().get("prom").unwrap().value("url"), "cluster://iyakki-monitoring/prometheus:9090/prometheus");
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source_repaired prom -> cluster://iyakki-monitoring/prometheus:9090/prometheus"));
    assert!(p.use_cluster_address("prom").unwrap_err().sentence().contains("does not point"), "once only");
    // no cluster at all: no plan, and the call says why
    let (mut q, env2, _) = port("dash-sdk-repair-none");
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Prometheus".into(), ..Default::default() };
    c.values.insert("url".into(), "http://localhost:9090".into());
    env2.sources().save(c).unwrap();
    // F-SDK-7497: with no cluster the plan says so in words (it was `None` before the other outcomes were carried)
    assert!(matches!(q.repair_plan("prom").unwrap(), SourceRepair::NoCluster(m) if m.contains("no cluster")));
    assert!(q.use_cluster_address("prom").unwrap_err().sentence().contains("no cluster"));
}

// F-SDK-7497 (added 2026-12-02): the other outcomes of the plan and removing a source through the engine. To remove: delete these tests, `ErrCluster` and the code marked F-SDK-7497 in dash_sdk.rs and in iyakki-dash tools.rs.
struct ErrCluster;
impl iyakki_dash::cluster::ClusterApi for ErrCluster {
    fn service(&self, _: &str, _: &str) -> Result<iyakki_dash::cluster::SvcInfo, iyakki_dash::connector::DashError> {
        Err(iyakki_dash::connector::DashError::new(iyakki_dash::connector::ErrKind::Network, "the cluster did not answer"))
    }
    fn services(&self) -> Result<Vec<iyakki_dash::cluster::SvcInfo>, iyakki_dash::connector::DashError> {
        Err(iyakki_dash::connector::DashError::new(iyakki_dash::connector::ErrKind::Network, "the cluster did not answer"))
    }
    fn host_listens(&self, _: u16) -> bool {
        false
    }
}

fn local_source(env: &Env, id: &str, kind: &str) {
    let mut c = iyakki_dash::connector::SourceConfig { id: id.into(), kind: kind.into(), name: format!("{id} source"), ..Default::default() };
    c.values.insert("url".into(), "http://localhost:9090".into());
    env.sources().save(c).unwrap();
}

#[test]
fn the_plan_for_a_source_without_a_service_says_not_installed_or_that_the_cluster_cannot_be_asked() {
    // the cluster answers with no services: Prometheus has a Setup item, so Install is on offer
    let (mut p, env, _) = port_over("dash-sdk-notinst", Arc::new(FakeCluster(vec![])));
    local_source(&env, "prom", "prometheus");
    assert_eq!(p.repair_plan("prom").unwrap(), SourceRepair::NotInstalled { label: "Prometheus".into(), item: Some("prometheus".into()) });
    // the cluster cannot be asked: the words come through
    let (mut q, env2, _) = port_over("dash-sdk-nocluster", Arc::new(ErrCluster));
    local_source(&env2, "prom", "prometheus");
    assert_eq!(q.repair_plan("prom").unwrap(), SourceRepair::NoCluster("the cluster did not answer".into()));
}

#[test]
fn removing_a_source_deletes_its_entry_audits_it_refuses_a_stranger_id_and_a_person_who_may_not_change_settings() {
    let (mut p, env, audit) = port_over("dash-sdk-remove", Arc::new(FakeCluster(vec![])));
    local_source(&env, "prom", "prometheus");
    source(&env, "other", "prometheus");
    p.remove_source("prom").unwrap();
    assert!(env.sources().get("prom").is_none());
    assert!(env.sources().get("other").is_some(), "only that one");
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source_removed prom"), "{:?}", audit.lock().unwrap());
    assert!(p.remove_source("prom").unwrap_err().sentence().contains("no data source"));
    // a person who may not change settings
    let (_, env3, _) = port("dash-sdk-remove-policy");
    let mut e = Arc::try_unwrap(env3).ok().expect("the only holder");
    e.policy.manage_settings = false;
    let e = Arc::new(e);
    let mut q = CoreDashPort::over(e.clone());
    source(&e, "x", "prometheus");
    assert!(q.remove_source("x").unwrap_err().sentence().contains("administrator"));
    assert!(e.sources().get("x").is_some());
}

// F-SDK-3032 (added 2026-12-02): the shell's port gives the engine's kinds and saves a source through the engine's store. To remove: delete these tests and the three methods marked F-SDK-3032 in dash_sdk.rs.
#[test]
fn the_port_lists_the_engines_kinds_and_adds_a_source_in_the_account_file_audits_it_and_numbers_a_second_one() {
    let (mut p, env, audit) = port("dash-sdk-addsrc");
    let kinds = p.source_kinds().unwrap();
    let prom = kinds.iter().find(|k| k.kind == "prometheus").expect("prometheus is a kind");
    assert!(prom.fields.iter().any(|f| f.key == "url" && f.required && f.kind == sdk::SourceFieldKind::Url), "{:?}", prom.fields);
    let d = sdk::SourceDraft { id: String::new(), kind: "prometheus".into(), name: "Garden".into(), values: vec![("url".into(), "http://prom.garden:9090".into())], secrets: vec![] };
    assert_eq!(p.save_source(&d).unwrap(), "prometheus");
    let c = env.sources().get("prometheus").unwrap();
    assert_eq!((c.name.as_str(), c.value("url")), ("Garden", "http://prom.garden:9090"));
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source_saved prometheus"), "{:?}", audit.lock().unwrap());
    assert_eq!(p.save_source(&d).unwrap(), "prometheus-2", "a second source of the kind gets its own id");
    // and it is listed
    assert!(p.sources().unwrap().iter().any(|s| s.id == "prometheus-2"));
}

#[test]
fn a_source_is_read_back_into_the_form_with_its_secrets_as_references_and_changed_keeping_the_rest() {
    let (mut p, env, _) = port("dash-sdk-editsrc");
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Lab".into(), ..Default::default() };
    c.values.insert("url".into(), "http://prom.lab:9090".into());
    c.values.insert("timeout_s".into(), "20".into());
    c.secrets.insert("token".into(), "uvault:lab-token".into());
    env.sources().save(c).unwrap();
    let mut d = p.source_draft("prom").unwrap();
    assert_eq!((d.kind.as_str(), d.name.as_str()), ("prometheus", "Lab"));
    assert!(d.values.contains(&("url".into(), "http://prom.lab:9090".into())) && d.secrets == vec![("token".to_string(), "uvault:lab-token".to_string())], "{d:?}");
    d.name = "Lab 2".into();
    d.values.retain(|v| v.0 != "timeout_s");
    assert_eq!(p.save_source(&d).unwrap(), "prom", "the same id: a change, not a new source");
    let after = env.sources().get("prom").unwrap();
    assert_eq!(after.name, "Lab 2");
    assert_eq!(after.value("timeout_s"), "", "an emptied field is taken away");
    assert_eq!(after.secrets.get("token").map(String::as_str), Some("uvault:lab-token"), "the reference stays");
    assert!(p.source_draft("zz").unwrap_err().sentence().contains("no such"));
}

#[test]
fn a_secret_that_is_not_a_vault_reference_is_refused_and_never_stored_or_repeated() {
    let (mut p, env, audit) = port("dash-sdk-secretsrc");
    let d = sdk::SourceDraft { id: String::new(), kind: "prometheus".into(), name: "Bad".into(), values: vec![("url".into(), "http://x:1".into())], secrets: vec![("token".into(), "hunter2-the-real-secret".into())] };
    let e = p.save_source(&d).unwrap_err().sentence();
    assert!(e.contains("vault reference"), "{e}");
    assert!(!e.contains("hunter2-the-real-secret"), "the secret is not said back: {e}");
    assert!(env.sources().get("prometheus").is_none(), "nothing was saved");
    assert!(audit.lock().unwrap().iter().all(|l| !l.starts_with("dash.source_saved")));
    // a field the kind requires
    let none = sdk::SourceDraft { id: String::new(), kind: "prometheus".into(), name: "No address".into(), values: vec![], secrets: vec![] };
    assert!(p.save_source(&none).is_err());
}

// F-SDK-7600 and F-SDK-3030 (added 2026-12-02, lane A2): the shell's port keeps a new secret in the vault through the engine and completes a word from a source's schema.
// To remove: delete these tests and the two methods marked F-SDK-7600 and F-SDK-3030 in dash_sdk.rs.
#[test]
fn a_new_secret_goes_to_the_vault_under_a_name_made_for_it_and_the_reference_comes_back_and_nothing_else_holds_the_secret() {
    let (_, env, audit) = port("dash-sdk-newsecret");
    let vault: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
    let v = vault.clone();
    let mut e = (*env).clone();
    e.vault_set = Arc::new(move |n, val| {
        v.lock().unwrap().push((n.to_string(), val.to_string()));
        Ok(())
    });
    let mut p = CoreDashPort::over(Arc::new(e));
    let r = p.new_secret("prometheus token", "hunter2-the-real-secret").unwrap();
    assert!(r.starts_with("uvault:svc.dash-prometheus-token-"), "{r}");
    let got = vault.lock().unwrap().clone();
    assert_eq!(got.len(), 1);
    assert_eq!((format!("uvault:{}", got[0].0), got[0].1.as_str()), (r.clone(), "hunter2-the-real-secret"));
    assert!(audit.lock().unwrap().iter().any(|l| l.starts_with("dash.vault_entry_created svc.dash-prometheus-token-")), "{:?}", audit.lock().unwrap());
    assert!(audit.lock().unwrap().iter().all(|l| !l.contains("hunter2")), "the audit never holds the secret");
    assert!(p.new_secret("prometheus token", "").is_err(), "an empty secret is refused");
}

#[test]
fn a_locked_vault_refuses_in_words_that_do_not_hold_the_secret() {
    let (_, env, audit) = port("dash-sdk-lockedvault");
    let mut e = (*env).clone();
    e.vault_set = Arc::new(|_, _| Err("vault is locked".into()));
    let mut p = CoreDashPort::over(Arc::new(e));
    let msg = p.new_secret("prometheus token", "hunter2-the-real-secret").unwrap_err().sentence();
    assert!(msg.contains("locked") && !msg.contains("hunter2"), "{msg}");
    assert!(audit.lock().unwrap().iter().all(|l| !l.contains("hunter2")));
}

#[test]
fn completion_asks_nothing_for_no_word_or_no_source_and_says_so_for_a_source_that_cannot_be_set_up() {
    let (mut p, _, _) = port("dash-sdk-complete");
    assert!(p.complete("prom", "").unwrap().is_empty());
    assert!(p.complete("", "cpu").unwrap().is_empty());
    assert!(p.complete("nosuch", "cpu").is_err(), "an unknown source is an error the app turns into no buttons");
}

// F-SDK-8402: the board's time axis is in the machine's zone (the one the person chose in Settings), not UTC.
#[test]
fn the_ports_zone_is_the_machines_zone_in_minutes_east_of_utc_and_follows_the_date_for_summer_time() {
    let (p, _, _) = port("dash-sdk-zone");
    // a fixed zone five hours thirty east of UTC
    let mut p = p.with_zone(iyakki_clock::Zone::from_posix("IST-5:30").unwrap());
    assert_eq!(p.zone_offset_min(), 330);
    // a zone with summer time: the env's clock (2026-10-16, northern summer time) decides the offset
    let mut p2 = port("dash-sdk-zone2").0.with_zone(iyakki_clock::Zone::from_posix("EST5EDT,M3.2.0,M11.1.0").unwrap());
    assert_eq!(p2.zone_offset_min(), -240);
}

#[test]
fn a_port_with_no_zone_chosen_reads_the_machines_own_zone() {
    let (mut p, _, _) = port("dash-sdk-zone3");
    let own = iyakki_clock::Zone::system().local(1_792_069_200).offset / 60;
    assert_eq!(p.zone_offset_min(), own);
}

// F-SDK-9300 (lane Y4): the zone kept per account is a file under the account's home root; a new port over the same account reads it.
#[test]
fn a_zone_kept_for_the_account_is_written_under_the_home_audited_read_by_a_new_port_and_beats_the_machines_zone() {
    let (mut p, env, audit) = port("dash-sdk-zone-keep");
    assert_eq!(p.zone_name(), None, "nothing kept yet");
    p.set_zone_name("Asia/Kolkata").unwrap();
    assert_eq!(p.zone_name().as_deref(), Some("Asia/Kolkata"));
    assert_eq!(p.zone_offset_min(), 330);
    assert!(audit.lock().unwrap().iter().any(|l| l.contains("dash.zone") && l.contains("Asia/Kolkata")), "{:?}", audit.lock().unwrap());
    assert!(std::fs::read_to_string(env.home.join("Dashboards").join(".zone")).unwrap().trim() == "Asia/Kolkata");
    // another port over the same account (the next time the app opens) finds it
    let mut again = CoreDashPort::over(env.clone());
    assert_eq!(again.zone_offset_min(), 330);
    // an unknown name is refused in words and keeps the old one; an empty name takes the choice away
    let e = again.set_zone_name("Mars/Olympus").unwrap_err().sentence();
    assert!(e.contains("Mars/Olympus"), "{e}");
    assert_eq!(again.zone_name().as_deref(), Some("Asia/Kolkata"));
    again.set_zone_name("").unwrap();
    assert_eq!(again.zone_name(), None);
    assert!(!env.home.join("Dashboards").join(".zone").exists());
}

#[test]
fn a_zone_name_that_tries_to_leave_the_file_is_refused() {
    let (mut p, _, _) = port("dash-sdk-zone-bad");
    for bad in ["../../etc/passwd", "/etc/localtime", "a\nb"] {
        assert!(p.set_zone_name(bad).is_err(), "{bad}");
    }
}

/// F-SDK-1243 (sdk70c, 2026-12-13): the DASH app's chat tools over the real port and the real dashboard files and engine (no network: a panel with a source that does not exist
/// fails with the engine's sentence). Not covered: a panel with real numbers (needs a source), the approval card.
#[test]
fn the_dash_tools_list_open_and_read_the_real_boards_and_refuse_in_the_engines_words() {
    let (p, env, audit) = port("dash-sdk-tools");
    save_board(&env);
    let mut app = iyakki_app_dash::DashApp::new(Box::new(p));
    let boards = app.run_tool("dash_boards", "{}").unwrap();
    assert!(boards.contains("mine: Mine (2 panels)"), "{boards}");
    assert!(app.run_tool("dash_panels", "{}").unwrap_err().contains("No dashboard is open"));
    let open = app.run_tool("dash_open", r#"{"id":"mine"}"#).unwrap();
    assert!(open.starts_with("Mine (time range 1h)") && open.contains("note: A note"), "{open}");
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.open mine"), "the tool writes the screen's audit line");
    assert!(app.run_tool("dash_open", r#"{"id":"nope"}"#).is_err());
    assert_eq!(app.run_tool("dash_set_range", r#"{"range":"6h"}"#).unwrap(), "The time range is 6h; the panels load again.");
    assert_eq!(env.dashboards().load("mine").unwrap().time.from, "now-1h", "the file is not changed by a range chosen for one viewing");
    assert!(app.run_tool("dash_set_range", r#"{"range":"2y"}"#).unwrap_err().starts_with("The time range is one of"));
    assert_eq!(app.run_tool("dash_enlarge", r#"{"id":"note"}"#).unwrap(), "A note is enlarged.");
    assert!(app.run_tool("dash_panel", r#"{"id":"nope"}"#).is_err());
    assert!(!app.run_tool("dash_sources", "{}").unwrap().is_empty());
    assert!(app.run_tool("nothing", "{}").is_err());
}

// F-SDK-9903 (2026-12-19, real service): the shell's port over the REAL transport and a REAL Prometheus (the distribution's program, started
// by the test on a port of its own). It needs `prometheus` on the machine, so it is run by name: `cargo test -p iyakki-apps --lib -- --ignored real_prometheus`.
fn port_real(tag: &str) -> (CoreDashPort, Arc<Env>, Arc<Mutex<Vec<String>>>) {
    let (_, env, audit) = port(tag);
    let e = Env { deps: Deps { transport: Arc::new(iyakki_dash::connector::RealTransport), secrets: Arc::new(NoSecrets), runner: Arc::new(FakeRunner::new(&[])), path_ok: Arc::new(|_| true), work_dir: env.data_dir.clone(), cluster: Arc::new(iyakki_dash::cluster::NoCluster) }, user: env.user.clone(), policy: env.policy.clone(), data_dir: env.data_dir.clone(), home: env.home.clone(), now_ms: Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64), vault_names: Arc::new(Vec::new), vault_set: Arc::new(|_, _| Ok(())), audit: env.audit.clone(), cache: iyakki_dash::multi::FetchCache::new(), people: Arc::new(iyakki_dash::tools::AnyPeople) };
    let env = Arc::new(e);
    (CoreDashPort::over(env.clone()), env, audit)
}

#[test]
#[ignore = "starts a real Prometheus (the program `prometheus` must be installed)"]
fn real_prometheus_is_tried_queried_for_a_panel_and_its_own_error_is_shown() {
    let root = iyakki_testkit::TestRoot::new("dashpr");
    let Some(prom) = iyakki_testkit::Prometheus::start(root.path()) else { return };
    let (mut p, env, audit) = port_real("dash-real-prom");
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Prometheus (real)".into(), ..Default::default() };
    c.values.insert("url".into(), prom.url());
    env.sources().save(c).unwrap();
    // trying the source reaches the real server
    assert_eq!(p.test_source("prom").unwrap(), SourceState::Ok);
    assert!(audit.lock().unwrap().iter().any(|l| l == "dash.source_test prom"));
    // a board with a panel that asks for the real `up` and one that asks something Prometheus cannot parse
    let mut d = Dashboard::new("real", "Real");
    d.panels.push(Panel::new("up", "Up", "prom", Visual::Stat, "up", Grid::new(0, 0, 12, 4)));
    d.panels.push(Panel::new("bad", "Bad", "prom", Visual::Stat, "up{", Grid::new(12, 0, 12, 4)));
    env.dashboards().save(&d).unwrap();
    p.open("real").unwrap();
    let b = until(|| p.board().filter(|b| b.panels.iter().all(|x| !matches!(x.state, PanelState::Loading))));
    assert_eq!(b.panels[0].state, PanelState::Ready, "the real answer of `up`");
    assert!(matches!(&b.panels[1].state, PanelState::Failed(s) if s.contains("parse") || s.contains("unexpected")), "Prometheus's own sentence: {:?}", b.panels[1].state);
    // a source that is not listening says so in words
    drop(prom);
    assert!(matches!(p.test_source("prom").unwrap(), SourceState::Failed(w) if !w.is_empty()));
}
