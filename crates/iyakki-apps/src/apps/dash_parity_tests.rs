//! F-SDK-2107: parity of the SDK DASH app (through the shell's port) with the old DASH tile over ONE scripted data source: both open the same board file of the same
//! person, ask the same server, and must send the same queries and end with the same number of series and the same headline number in each panel.
//! The server is a scripted Prometheus (a matrix of three series, a vector with one sample); nothing touches a network. What is NOT compared here is the look
//! (the two draw differently by design: the old tile is checked in `dash_tests.rs`, the SDK app in `iyakki-app-dash`). To remove: delete this file and its `mod`
//! line in `dash_sdk.rs`; it goes away with the old tile (F-SDK-7909, parked).

use std::sync::{Arc, Mutex};

use iyakki_dash::connector::{Deps, NetOptions, SecretResolver, Transport, Zeroizing};
use iyakki_dash::model::{Dashboard, Grid, Panel, Unit, Visual};
use iyakki_dash::tools::Env;
use iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_shared::wsexec::FakeRunner;
use iyakki_ui_sdk::dash::{Body, DashPort, PanelState};

use super::*;
use crate::apps::dash::DashApp as OldDash;
use crate::apps::tests::{cx_with_admin_store, temp_dir};
use crate::apps::App;
use crate::ui::Event;

const NOW: i64 = 1_792_069_200_000;

/// The scripted server: it answers by what the request line contains and remembers every line (without the time, which both sides take from the same clock).
struct Up(Mutex<Vec<String>>);

impl Upstream for Up {
    fn request(&self, method: &str, url: &str, _: &[(String, String)], body: &[u8]) -> Result<UpstreamResponse, String> {
        let line = format!("{method} {url} {}", String::from_utf8_lossy(body));
        self.0.lock().unwrap().push(line.clone());
        let ok = |b: String| Ok(UpstreamResponse { status: 200, body: b.into_bytes() });
        if line.contains("query_range") {
            let series: Vec<String> = (0..3)
                .map(|k| {
                    let pts: Vec<String> = (0..60).map(|i| format!("[{},\"{}\"]", 1_792_065_600 + i * 60, 10.0 * (k + 1) as f64 + i as f64)).collect();
                    format!(r#"{{"metric":{{"instance":"node-{k}"}},"values":[{}]}}"#, pts.join(","))
                })
                .collect();
            return ok(format!(r#"{{"status":"success","data":{{"resultType":"matrix","result":[{}]}}}}"#, series.join(",")));
        }
        if line.contains("/api/v1/query?") {
            return ok(r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"instance":"a"},"value":[1792069200,"42.5"]}]}}"#.into());
        }
        Ok(UpstreamResponse { status: 404, body: format!("no rule for {line}").into_bytes() })
    }
}

struct Tr(Arc<Up>);
impl Transport for Tr {
    fn upstream(&self, _: &NetOptions) -> Result<Arc<dyn Upstream>, String> {
        Ok(self.0.clone())
    }
}

struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn resolve(&self, _: &str) -> Result<Zeroizing<String>, String> {
        Err("no such secret".into())
    }
}

/// One person's environment over its own folder and its own scripted server, with the data source `prom` saved and the board `checkout` written.
fn env_of(tag: &str, user: &str, policy: iyakki_sec::policy::Policy) -> (Arc<Env>, Arc<Up>, Dashboard) {
    let dir = temp_dir(&format!("dash-parity-{tag}"));
    let up = Arc::new(Up(Mutex::new(vec![])));
    let env = Arc::new(Env {
        user: user.into(),
        policy,
        data_dir: dir.clone(),
        home: dir.join("home"),
        deps: Deps { transport: Arc::new(Tr(up.clone())), secrets: Arc::new(NoSecrets), runner: Arc::new(FakeRunner::new(&[])), path_ok: Arc::new(|_| true), work_dir: dir.clone(), cluster: Arc::new(iyakki_dash::cluster::NoCluster) },
        now_ms: Arc::new(|| NOW),
        vault_names: Arc::new(Vec::new),
        vault_set: Arc::new(|_, _| Ok(())),
        audit: Arc::new(|_, _| {}),
        cache: iyakki_dash::multi::FetchCache::new(),
        people: Arc::new(iyakki_dash::tools::AnyPeople),
    });
    let mut c = iyakki_dash::connector::SourceConfig { id: "prom".into(), kind: "prometheus".into(), name: "Prod".into(), ..Default::default() };
    c.values.insert("url".into(), "http://prom.internal:9090".into());
    env.sources().save(c).unwrap();
    let mut d = Dashboard::new("checkout", "Checkout");
    d.add_panel(Panel::new("cpu", "CPU by node", "prom", Visual::Area, "rate(cpu[5m])", Grid::new(0, 0, 12, 8)).unit(Unit::Percent).legend_format("{{instance}}")).unwrap();
    d.add_panel(Panel::new("load", "Load", "prom", Visual::Stat, "node_load1", Grid::new(0, 0, 6, 5)).unit(Unit::Number)).unwrap();
    d.add_panel(Panel::new("note", "Note", "", Visual::Text, "", Grid::new(0, 0, 6, 4))).unwrap();
    env.dashboards().save(&d).unwrap();
    (env, up, d)
}

/// The queries one side sent, as a sorted list of the part that names the question (the metric expression), so the order threads ran in does not matter.
fn questions(up: &Up) -> Vec<String> {
    let mut v: Vec<String> = up.0.lock().unwrap().iter().filter(|l| l.contains("query")).map(|l| l.split('?').nth(1).unwrap_or("").split('&').find(|p| p.starts_with("query=")).unwrap_or("").to_string()).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn the_old_tile_and_the_sdk_app_ask_the_same_questions_and_end_with_the_same_numbers_over_one_scripted_source() {
    let cx = cx_with_admin_store("dash-parity");
    // the old tile
    let (old_env, old_up, board) = env_of("old", &cx.session.user, cx.session.policy.clone());
    let mut old = OldDash::with_env(&cx, old_env);
    old.open_dashboard_for_test(board);
    let wall = std::time::Instant::now();
    let old_series = loop {
        old.handle(&Event::Tick, &cx);
        let st = old.state();
        let g = st.lock().unwrap();
        if g.results.contains_key("cpu") && g.results.contains_key("load") {
            break (g.results["cpu"].summary.clone(), g.results["load"].summary.clone());
        }
        drop(g);
        assert!(wall.elapsed() < std::time::Duration::from_secs(30), "the old tile never got its data");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    // the SDK app's port
    let (new_env, new_up, _) = env_of("new", &cx.session.user, cx.session.policy.clone());
    let mut port = CoreDashPort::over(new_env);
    port.open("checkout").unwrap();
    let b = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match port.board() {
        Some(b) if b.panels.iter().all(|p| !matches!(p.state, PanelState::Loading)) => Ok(b),
        _ => Err("the port did not settle".to_string()),
    });
    // same questions to the server
    let (qo, qn) = (questions(&old_up), questions(&new_up));
    assert!(!qo.is_empty(), "the old tile asked something: {:?}", old_up.0.lock().unwrap());
    assert_eq!(qo, qn, "the two sides send the same queries");
    // same answers: three series in the area panel, one headline in the stat panel, the text panel asks nothing
    assert!(old_series.0.contains("3 series"), "{:?}", old_series);
    let cpu = b.panels.iter().find(|p| p.id == "cpu").unwrap();
    assert!(matches!(&cpu.body, Body::Lines(l) if l.len() == 3), "{:?}", cpu.body);
    let load = b.panels.iter().find(|p| p.id == "load").unwrap();
    assert!(matches!(&load.body, Body::Stat { value, .. } if (*value - 42.5).abs() < 1e-9), "{:?}", load.body);
    assert!(old_series.1.contains("42.5"), "{:?}", old_series);
    let note = b.panels.iter().find(|p| p.id == "note").unwrap();
    assert_eq!(note.state, PanelState::Ready);
    assert!(old_up.0.lock().unwrap().iter().all(|l| !l.contains("note")) && new_up.0.lock().unwrap().iter().all(|l| !l.contains("note")), "a text panel asks nothing");
}
