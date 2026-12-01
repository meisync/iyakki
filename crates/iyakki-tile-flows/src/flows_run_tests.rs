//! Tests of the run view's colour of a run status and of its pretty-printed values. The run drawing needs a whole run and a window,
//! so it is not built here.

use super::*;
use iyakki_flow::model::RunStatus;
use iyakki_uikit::fx::{AMBER, CYAN, MAGENTA};
use iyakki_uikit::gfx::rgb;
use iyakki_uikit::ui::{ERR, MUTED, OK};
use serde_json::json;

#[test]
fn each_run_status_has_its_colour_in_the_run_list() {
    assert_eq!(status_color(RunStatus::Succeeded), OK);
    assert_eq!(status_color(RunStatus::Failed), ERR);
    assert_eq!(status_color(RunStatus::Blocked), MAGENTA);
    assert_eq!(status_color(RunStatus::Retrying), AMBER);
    assert_eq!(status_color(RunStatus::Healing), AMBER);
    assert_eq!(status_color(RunStatus::Running), CYAN);
    assert_eq!(status_color(RunStatus::Scheduled), rgb(120, 170, 255));
    assert_eq!(status_color(RunStatus::Queued), rgb(120, 170, 255));
    assert_eq!(status_color(RunStatus::Cancelled), MUTED);
}

#[test]
fn a_value_is_shown_as_indented_json_lines() {
    assert_eq!(pretty(&json!({"a": 1})), vec!["{", "  \"a\": 1", "}"]);
}
