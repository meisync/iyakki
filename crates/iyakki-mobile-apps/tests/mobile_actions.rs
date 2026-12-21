//! The row-to-call map for Run or Open (F-MOB-187; written before the code, red then green): which feature rows the computer offers a call for,
//! and through which of the core's own calls. The map is plain text the computer keeps (one line a row: id, the button's label, the call), a
//! row is offered only when the core's runner KNOWS the call, and running goes through that runner, which asks its own approval. Additive: a
//! computer with no map offers nothing, as before.
use iyakki_mobile_apps::actions::{ActionMap, MapFeatures, Runner};
use iyakki_mobile_apps::features::{serve_features, FeaturePort, MemFeatures};
use iyakki_mobile_apps::scope::{Scope, ScopeSet};
use iyakki_mobile_apps::wire::Answer;
use iyakki_ui_sdk::work::WorkError;

const MATRIX: &str = "| F-A-1 | One | P1 | partial | P1 | 100/50 | none | — | n |\n| F-A-2 | Two | P1 | done | P1 | 100/100 | none | — | n |\n| F-A-3 | Three | P1 | done | P1 | 100/100 | none | — | n |\n";

struct RunnerMem {
    known: Vec<&'static str>,
    ran: Vec<String>,
    refuse: bool,
}

impl Runner for RunnerMem {
    fn knows(&self, call: &str) -> bool {
        self.known.contains(&call)
    }
    fn run(&mut self, call: &str) -> Result<String, WorkError> {
        if self.refuse {
            return Err(WorkError::Refused("The person at the computer said no.".into()));
        }
        self.ran.push(call.to_string());
        Ok(format!("Started {call}."))
    }
}

#[test]
fn the_map_reads_lines_and_drops_what_is_not_safe_or_not_a_row() {
    let text = "# comment\n\nF-A-1\tOpen the files\tapp.open:files\nF-A-1\tSecond try\tapp.open:other\nF-A-2\tBad call\tapp open; rm\nnot-a-row\tx\tapp.open:y\nF-A-3\t\tapp.open:z\nF-A-4\tLabel with\u{7}bell\tapp.open:z\nF-A-5\tOk\tapp.open:five";
    let m = ActionMap::parse(text);
    assert_eq!(m.get("F-A-1"), Some(("Open the files", "app.open:files")), "the first line of a row wins");
    assert_eq!(m.get("F-A-5"), Some(("Ok", "app.open:five")));
    for gone in ["F-A-2", "F-A-3", "F-A-4", "not-a-row"] {
        assert_eq!(m.get(gone), None, "{gone}");
    }
    assert_eq!(ActionMap::parse("").len(), 0);
    let many: String = (0..500).map(|i| format!("F-X-{i}\tgo\tapp.open:x\n")).collect();
    assert_eq!(ActionMap::parse(&many).len(), 200);
}

#[test]
fn a_row_is_offered_only_when_it_is_in_the_map_and_the_core_knows_the_call_and_nothing_else_changes() {
    let map = ActionMap::parse("F-A-1\tOpen the files\tapp.open:files\nF-A-2\tOpen the notes\tapp.open:gone\n");
    let mut inner = MemFeatures::new(MATRIX);
    let mut runner = RunnerMem { known: vec!["app.open:files"], ran: vec![], refuse: false };
    let mut p = MapFeatures::new(&mut inner, &map, &mut runner);
    assert_eq!(p.action("F-A-1"), Some("Open the files".to_string()));
    assert_eq!(p.action("F-A-2"), None, "the core does not know that call");
    assert_eq!(p.action("F-A-3"), None, "not in the map");
    assert!(p.matrix().unwrap().contains("F-A-3"));
}

#[test]
fn run_goes_through_the_cores_runner_with_the_row_checked_by_the_serving_side_and_its_refusal_comes_back_in_words() {
    let map = ActionMap::parse("F-A-1\tOpen the files\tapp.open:files\n");
    let ctl = ScopeSet::phone_default().with(Scope::WorkControl);
    let mut inner = MemFeatures::new(MATRIX);
    let mut runner = RunnerMem { known: vec!["app.open:files"], ran: vec![], refuse: false };
    let mut audit = Vec::new();
    {
        let mut p = MapFeatures::new(&mut inner, &map, &mut runner);
        let a = Answer::parse(&serve_features(&mut p, ctl, "call 1 features.act\tF-A-1", &mut |x, y| audit.push(format!("{x} {y}")))).unwrap();
        assert!(a.result.is_ok());
        // a row that is not in the map is refused before the runner is touched
        let a = Answer::parse(&serve_features(&mut p, ctl, "call 2 features.act\tF-A-3", &mut |_, _| {})).unwrap();
        assert_eq!(a.result.unwrap_err().0, "refused");
        // without the control scope nothing reaches the runner
        let a = Answer::parse(&serve_features(&mut p, ScopeSet::phone_default(), "call 3 features.act\tF-A-1", &mut |_, _| {})).unwrap();
        assert_eq!(a.result.unwrap_err().0, "scope");
    }
    assert_eq!(runner.ran, vec!["app.open:files".to_string()]);
    assert!(audit.iter().any(|l| l == "mobile.call features.act F-A-1 done"), "{audit:?}");
    // the person at the computer said no: their words reach the phone
    runner.refuse = true;
    let mut p = MapFeatures::new(&mut inner, &map, &mut runner);
    let e = Answer::parse(&serve_features(&mut p, ctl, "call 4 features.act\tF-A-1", &mut |_, _| {})).unwrap().result.unwrap_err();
    assert_eq!(e, ("refused".to_string(), "The person at the computer said no.".to_string()));
}
