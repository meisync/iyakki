//! The Apps and AI Settings pages on the fake port of lane ST-B (`settings_b_fakes_tests.rs`): a change is made and audited, someone who is not an
//! administrator is refused and the refusal is audited, a refused or empty answer is shown in words, and the page draws at several sizes.
//! The settings, the audit lines, the person and the clock are in memory; nothing sleeps. One module per page.

use super::b_fakes_tests::FakeB;
use super::super::settings_port::SettingsDataPort;
use super::*;
use crate::apps::tests::{cx_with_admin_store, temp_dir};
use std::sync::atomic::Ordering;

const SIZES: [(u32, u32); 5] = [(360, 740), (800, 480), (1280, 720), (1920, 1080), (480, 600)];

fn app_on(tag: &str, tab: Tab) -> SettingsApp {
    let cx = cx_with_admin_store(tag);
    let mut a = SettingsApp::new(&cx);
    a.go_to(tab);
    a
}

fn failed(a: &SettingsApp) -> Option<String> {
    a.status().filter(|s| !s.1).map(|s| s.0.clone())
}

fn said(a: &SettingsApp) -> Option<String> {
    a.status().filter(|s| s.1).map(|s| s.0.clone())
}

fn blank(w: u32, h: u32) -> (Gfx, R) {
    let mut g = Gfx::new(w, h);
    g.clear(rgb(0, 0, 0));
    (g, R::new(0.0, 72.0, w as f32, h as f32 - 72.0))
}

#[path = "settings_b_ports_tests/app_events_tests.rs"]
mod app_events;

#[path = "settings_b_ports_tests/app_access_tests.rs"]
mod app_access;

#[path = "settings_b_ports_tests/host_access_tests.rs"]
mod host_access;

#[path = "settings_b_ports_tests/rag_order_tests.rs"]
mod rag_order;

#[path = "settings_b_ports_tests/skills_tests.rs"]
mod skills;

#[path = "settings_b_ports_tests/alexa_page_tests.rs"]
mod alexa_page;

#[path = "settings_b_ports_tests/gemini_card_tests.rs"]
mod gemini_card;

#[path = "settings_b_ports_tests/gemini_voice_tests.rs"]
mod gemini_voice;

#[path = "settings_b_ports_tests/model_options_tests.rs"]
mod model_options;

#[path = "settings_b_ports_tests/model_router_tests.rs"]
mod model_router;

#[path = "settings_b_ports_tests/assistant_tests.rs"]
mod assistant;

/// Run the jobs a page started to the end (they are threads: the page picks their answers up on a tick). The page's own application of the
/// answer uses a throwaway shell context here; the tests that care about the answer call the page's `..._job_done` with the port instead.
fn finish_jobs(a: &mut SettingsApp) {
    let cx = cx_with_admin_store("b-finish-jobs");
    let mut spins = 0u32;
    while a.is_busy() && spins < 5_000_000 {
        a.handle(&Event::Tick, &cx);
        spins += 1;
        std::thread::yield_now();
    }
    assert!(!a.is_busy(), "the job did not finish");
}

#[path = "settings_b_ports_tests/model_host_tests.rs"]
mod model_host;

#[path = "settings_b_ports_tests/agents_tests.rs"]
mod agents;

#[path = "settings_b_ports_tests/rag_tests.rs"]
mod rag;

#[path = "settings_b_ports_tests/models_and_lemonade_tests.rs"]
mod models_and_lemonade;

#[path = "settings_b_ports_tests/voice_tests.rs"]
mod voice;

#[path = "settings_b_ports_tests/wake_phrase_tests.rs"]
mod wake_phrase;
