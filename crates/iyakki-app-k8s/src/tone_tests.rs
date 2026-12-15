//! F-SDK-2101: the rows of the table are coloured by how the objects are doing (the Look's own colours).

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::k8s::Health;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use iyakki_ui_sdk::table::Tone as RowTone;

use super::*;

fn host(mem: &MemK8s, look: Look) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), look, Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn colour_of(l: &DisplayList, text: &str) -> [u8; 4] {
    l.ops
        .iter()
        .find_map(|o| match o {
            Op::Text { color, text: t, .. } if t == text => Some(*color),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {text:?}: {:?}", l.texts()))
}

fn row(health: Health, warn: bool) -> ResRow {
    ResRow { name: "x".into(), ns: "n".into(), cells: vec!["x".into()], health, warn }
}

#[test]
fn health_and_a_warning_event_choose_the_tone() {
    assert_eq!(tone_of(&row(Health::Good, false)), RowTone::Good);
    assert_eq!(tone_of(&row(Health::Warn, false)), RowTone::Warn);
    assert_eq!(tone_of(&row(Health::Bad, false)), RowTone::Bad);
    assert_eq!(tone_of(&row(Health::Idle, false)), RowTone::Dim);
    assert_eq!(tone_of(&row(Health::Good, true)), RowTone::Warn, "a warning event shows as a warning whatever the health");
    assert_eq!(tone_of(&row(Health::Bad, true)), RowTone::Warn);
}

#[test]
fn a_crashing_pod_is_drawn_in_the_looks_error_colour_and_a_running_one_in_its_ok_colour() {
    let mem = MemK8s::demo();
    for look in [Look::default(), iyakki_ui_sdk::skins::shipped().into_iter().find(|(k, _)| k == "material-light").and_then(|(_, a)| a.ok()).map(|a| a.look).unwrap_or_default()] {
        let th = look.theme;
        let mut h = host(&mem, look);
        let l = h.record();
        assert_eq!(colour_of(&l, "CrashLoopBackOff"), th.err);
        let good = h.app.rows().iter().find(|r| r.health == Health::Good && !r.warn).expect("the demo has a healthy pod");
        let word = good.cells.iter().find(|c| c.as_str() == "Running").cloned().unwrap_or_else(|| good.cells[0].clone());
        assert_eq!(colour_of(&l, &word), th.ok, "{word}");
        // the words are the same whatever the colour: the status is a cell
        assert!(l.texts().iter().any(|t| *t == "CrashLoopBackOff"));
    }
}
