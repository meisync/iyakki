#[path = "../chat_port_tests.rs"]
mod chat_port_tests;
#[path = "../chat_fake_tests.rs"]
mod chat_port_fake_tests;
mod chat_browser_data_tests;
#[path = "../chat_browser_downloads_tests.rs"]
mod chat_browser_data_downloads_tests;
mod chat_camvision_tests;
mod chat_embedbrowser_tests;
mod chat_appevents_tests;
mod chat_embedcameras_tests;
mod chat_features_tests;
mod chat_work_tests;
mod chat_apptools_offer_tests;
mod chat_soundvoice_tests;
mod chat_embedmedia_tests;
mod chat_hostname_tests;
mod chat_tales_add_tests;
mod chat_annotate_tests;
mod chat_app_open_tests;
mod chat_open_site_tests;
mod toolreg_builtin_tests;
mod chat_themes_tests;
#[path = "../chat_monitor_tests.rs"]
mod chat_monitor_tests;
#[path = "../chat_devicetest_tests.rs"]
mod chat_devicetest_tests;
#[path = "../chat_resume_tests.rs"]
mod chat_resume_tests;
mod chat_runs_tests;
mod chat_widgets_tests;
#[path = "../chat_settings_tests.rs"]
mod chat_settings_tests;
#[path = "../chat_reachability_tests.rs"]
mod chat_settings_reach;
mod core_run_tests;
mod browser_config_tests;
mod browser_thumbs_tests;
mod browser_report_tests;
mod browser_plugins_tests;
#[path = "../browser_block_tests.rs"]
mod browser_block_tests;
mod browser_data_tests;
mod browser_forms_tests;

/// `AppCx` forwards every inherent method of `RunCx` by name, so an app port trait implemented for `AppCx` can never capture a call meant for the context
/// (a port that forwards to the context by name would call itself and overflow the stack: found 2026-11-29 in the first run after the move).
#[test]
fn the_apps_context_forwards_every_method_of_the_engines_context() {
    fn names(src: &str) -> Vec<String> {
        let mut v: Vec<String> = src.lines().filter_map(|l| l.strip_prefix("    pub fn ")).filter_map(|l| l.split(['(', '<']).next()).map(str::to_string).collect();
        v.sort();
        v
    }
    let engine = include_str!("../../../../iyakki-chatrun/src/apps/mod.rs");
    let engine = &engine[engine.find("impl RunCx {").unwrap()..];
    let engine = &engine[..engine.find("\n}\n").unwrap()];
    let apps = include_str!("../mod.rs");
    let apps = &apps[apps.find("/// Every method of [`RunCx`], forwarded").unwrap()..];
    let apps = &apps[apps.find("impl AppCx {").unwrap()..];
    let apps = &apps[..apps.find("\n}\n").unwrap()];
    assert_eq!(names(engine), names(apps), "a method of RunCx has no forwarder on AppCx (or the other way round): add it in apps/mod.rs");
}
mod mine_spawn_tests;
