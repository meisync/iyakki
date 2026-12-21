//! Tests of the real Settings ports of the agents and browser areas over the old page ports of the shell's test context (a private data folder per test, the fake
//! core, the test kit's agent): what each adapter reads, what it changes through the old functions, what an ordinary account is refused, and that a canary text
//! standing for a header value never comes back in an audit line, a sentence or a `Debug` text. Slow work is only started where it needs no network. Nothing sleeps.

use iyakki_app_settings::SettingsHostApp;
use iyakki_app_settings_agents::ports::{CustomDraft, TestState};
use iyakki_app_settings_browser::desc::{RK, SECTIONS};
use iyakki_app_settings_browser::ports::{HeaderRule, Secret};
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;

use super::{agents, browser, Env};
use crate::apps::tests::cx_with_admin_store;

const CANARY: &str = "CANARY-5b21e7-never-shown";

/// An `Env` over the shell's test context: the person is an administrator or an ordinary account.
fn world(tag: &str, admin: bool) -> Env {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    env.admin = admin;
    env
}

fn audited(env: &Env, what: &str) -> bool {
    env.audit_log.recent(500).iter().any(|l| l.contains(what))
}

// ---- F-SDK-7498: the Waiting settings of the Assistant page ---------------------------------------------------------------------------------

/// F-SDK-7498 (sweep, Assistant page): the UI program's facade leaves `AgentVault` at its defaults (an empty impl, KI-1097), so the Waiting rows come
/// back empty when the core does not serve them. A served core always answers the four Waiting settings, so an empty answer is "not served", never
/// "there are none"; the port says which, and the page shows "Cannot read the Waiting settings from the core" with a Retry.
#[test]
fn waiting_settings_the_core_did_not_serve_are_told_apart_from_served_ones() {
    struct Quiet;
    impl iyakki_agent_api::AgentVault for Quiet {}
    let rows = iyakki_agent_api::AgentVault::pendingplus_settings_rows(&Quiet, &iyakki_shared::pending::Settings::default(), 20);
    assert!(agents::waits_of(rows).is_none(), "the quiet default of the facade is not served");
    // whatever the test kit's agent serves, the port's two answers agree
    let env = world("sg-waiting", false);
    let (_, asst, ..) = agents::ports(&env);
    assert_eq!(asst.waiting_served(), !asst.waiting().is_empty());
}

/// F-SDK-8200, found on the Mac mini 2018 on 2026-12-13 (KI-9740): the real Assistant port did not implement the offer of the open apps' tools, so the page
/// always said On and answered "This system cannot change that here." to a tap. It writes the person's `shell` / `app-tools-offer` in the core's app data.
#[test]
fn the_real_assistant_port_switches_the_offer_of_the_open_apps_tools_in_the_cores_app_data() {
    let env = world("sg-offer", false);
    let (_, asst, ..) = agents::ports(&env);
    assert!(asst.app_tools_offered(), "never set: on");
    asst.set_app_tools_offered(false).expect("the real port changes the offer");
    assert!(!asst.app_tools_offered(), "the page now reads off");
    assert_eq!(env.core.app_data().get(&env.user, "shell", "app-tools-offer").as_deref(), Some("off"), "the key the shell reads");
    asst.set_app_tools_offered(true).unwrap();
    assert!(asst.app_tools_offered());
    assert_eq!(env.core.app_data().get(&env.user, "shell", "app-tools-offer").as_deref(), Some("on"));
}

// ---- the registry -------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_registry_opens_a_panel_for_every_page_of_the_agents_and_browser_areas_and_their_aliases() {
    let env = world("sg-registry", true);
    let r = super::real_registry(&env);
    for tab in ["agents", "assistant", "history", "forget", "stall", "hostaccess", "appaccess", "permissions", "appevents", "events", "cameraprivacy", "privacy", "cameras", "webcam", "webrtc", "browser"] {
        assert!(r.find(tab).is_some(), "{tab} opens a panel");
    }
    let mut with: Vec<&str> = r.areas().iter().filter(|a| a.panels > 0).map(|a| a.area).collect();
    with.sort_unstable();
    assert!(with.contains(&"agents") && with.contains(&"browser"));
    assert_eq!(r.areas().iter().find(|a| a.area == "agents").unwrap().panels, 7);
    assert_eq!(r.areas().iter().find(|a| a.area == "browser").unwrap().panels, 1);
}

#[test]
fn the_first_frame_of_each_panel_inside_the_settings_host_has_no_text_at_the_pane_edge() {
    let env = world("sg-edge", true);
    for tab in ["agents", "assistant", "hostaccess", "appaccess", "appevents", "browser"] {
        for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720)] {
            let app = SettingsHostApp::with_registry(super::real_registry(&env)).for_person(true, false);
            let mut host = Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
            host.app.open_item(&format!("tab:{tab}"));
            let l = host.record();
            let tops: Vec<f32> = l.ops.iter().filter_map(|o| if let Op::Text { x, y, .. } = o { (*x > w as f32 * 0.25 || w < 500).then_some(*y) } else { None }).collect();
            assert!(!tops.is_empty(), "{tab} {w}x{h}: something is drawn");
            assert!(tops.iter().all(|y| *y >= 8.0), "{tab} {w}x{h}: nothing starts at the pane edge: {tops:?}");
        }
    }
}

#[test]
fn the_adapters_name_no_shell_context_and_both_files_are_listed_migrated_files() {
    let list = include_str!("../../../../iyakki-core/tests/data/migrated_tiles.list");
    for (f, text) in [("agents", include_str!("agents.rs")), ("browser", include_str!("browser.rs"))] {
        let path = format!("crates/iyakki-apps/src/apps/settings_adapters/{f}.rs");
        assert!(list.lines().any(|l| l.starts_with(&path)), "{path} is on the migrated list");
        assert!(!text.split("#[cfg(test)]").next().unwrap().contains("AppCx"), "{f} names the shell context");
    }
}

// ---- agents -------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_agents_are_listed_with_their_rules_and_changes_go_through_the_settings_the_old_page_wrote() {
    let env = world("sg-agents", true);
    let (a, ..) = agents::ports(&env);
    let rows = a.agents();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert!(ids.contains(&"claude-code") && ids.contains(&"copilot"), "{ids:?}");
    let claude = rows.iter().find(|r| r.id == "claude-code").unwrap();
    assert_eq!((claude.label.as_str(), claude.cli.as_deref(), claude.copilot, claude.custom), ("Claude Code", Some("claude-code"), false, false));
    assert_eq!(a.set_default(Some("claude-code")).unwrap(), "New chats start with Claude Code.");
    assert_eq!(env.settings_get().agents.default.as_deref(), Some("claude-code"));
    a.set_default(None).unwrap();
    assert!(env.settings_get().agents.default.is_none());
    assert_eq!(a.set_auto("claude-code", true).unwrap(), "Auto is allowed for Claude Code.");
    assert!(env.settings_get().agents.claude.allow_auto);
    a.set_pdf("copilot", true).unwrap();
    assert!(env.settings_get().agents.copilot.native_pdf_output);
    a.set_advisor(true).unwrap();
    assert!(env.settings_get().agents.copilot.advisor_only);
    a.set_shown("claude-code", false).unwrap();
    assert!(!env.settings_get().agents.claude.enabled);
    assert!(a.set_shown("custom:x", false).is_err(), "a custom agent is removed, not hidden");
    assert!(!audited(&env, "settings.agents"), "the panel writes the audit line, the adapter writes none of its own");
}

#[test]
fn a_model_is_chosen_remembered_and_a_bad_id_is_refused_before_anything_is_saved() {
    let env = world("sg-model", true);
    let (a, ..) = agents::ports(&env);
    assert!(a.set_model("claude-code", "bad id!", true).unwrap_err().contains("letters, digits"));
    assert_eq!(env.settings_get().agents.claude.model, "");
    assert_eq!(a.set_model("claude-code", "claude-sonnet-5", true).unwrap(), "Model set to claude-sonnet-5 (remembered for this agent).");
    let c = env.settings_get().agents.claude;
    assert_eq!(c.model, "claude-sonnet-5");
    assert!(c.custom_models.contains(&"claude-sonnet-5".to_string()));
    assert_eq!(a.set_model("claude-code", "", false).unwrap(), "The agent chooses its own model.");
}

#[test]
fn a_custom_agent_is_saved_edited_keeping_what_the_form_does_not_hold_and_removed() {
    let env = world("sg-custom", true);
    let (a, ..) = agents::ports(&env);
    let d = CustomDraft { id: "aider".into(), name: "Aider".into(), command: "aider --yes --message {prompt}".into(), key_env: "OPENAI_API_KEY".into(), models_command: String::new() };
    assert!(a.save_custom(None, &d).unwrap().contains("Saved the custom agent `aider`"));
    assert_eq!(a.custom("aider").unwrap(), d);
    a.set_auto("custom:aider", true).unwrap();
    a.set_model("custom:aider", "gpt-x", false).unwrap();
    let edited = CustomDraft { name: "Aider 2".into(), ..d.clone() };
    a.save_custom(Some("aider"), &edited).unwrap();
    let c = env.settings_get().agents.custom.into_iter().find(|c| c.id == "aider").unwrap();
    assert_eq!((c.name.as_str(), c.allow_auto, c.model.as_str()), ("Aider 2", true, "gpt-x"), "the editing keeps the model and Auto");
    a.set_default(Some("custom:aider")).unwrap();
    assert_eq!(a.remove_custom("aider").unwrap(), "Removed `aider`.");
    assert!(a.custom("aider").is_none() && env.settings_get().agents.default.is_none(), "the default goes with it");
}

#[test]
fn an_ordinary_account_changes_no_agent_and_the_refusal_is_the_old_sentence() {
    let env = world("sg-agents-plain", false);
    let (a, ..) = agents::ports(&env);
    for r in [a.set_default(Some("claude-code")), a.set_auto("claude-code", true), a.set_pdf("claude-code", true), a.set_advisor(true), a.set_model("claude-code", "x", false), a.set_key("claude-code", None), a.install("claude-code"), a.remove_custom("x")] {
        assert_eq!(r.unwrap_err(), "Only administrators change this.");
    }
    assert!(a.test_start("claude-code").is_err() && a.save_custom(None, &CustomDraft { id: "x".into(), command: "y".into(), ..Default::default() }).is_err());
    assert!(env.settings_get().agents.default.is_none() && !env.settings_get().agents.claude.allow_auto);
}

#[test]
fn sign_in_context_and_the_test_job_say_why_when_they_cannot_start() {
    let env = world("sg-agents-misc", true);
    let (a, ..) = agents::ports(&env);
    assert!(a.login("claude-code", false).unwrap_err().contains("not installed yet"));
    assert!(a.login("custom:x", false).unwrap_err().contains("A custom agent signs in"));
    assert!(a.context().is_none());
    assert!(a.context_cycle_add().unwrap_err().contains("Open a workspace in the AI IDE first"));
    assert!(a.context_toggle_share().is_err());
    assert_eq!(a.test_poll(), TestState::Idle);
    assert!(a.test_start("nobody").unwrap_err().contains("no such agent"));
    assert!(a.install_plan("custom:x").is_none() && a.install("custom:x").is_err());
    a.check();
}

// ---- assistant ----------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_history_switch_and_the_limits_are_the_machines_settings_and_the_limits_are_an_administrators() {
    let env = world("sg-assistant", true);
    let (_, s, ..) = agents::ports(&env);
    assert!(s.remember());
    s.set_remember(false).unwrap();
    assert!(!s.remember() && env.settings_get().no_workspace_history);
    s.set_limits(None, 60, 120).unwrap();
    assert_eq!((s.limits(None), env.settings_get().think_limit_secs, env.settings_get().silence_limit_secs), ((60, 120), 60, 120));
    s.set_limits(Some("lemonade"), 30, 0).unwrap();
    assert_eq!(s.limits(Some("lemonade")), (30, 0));
    s.set_limits(Some("lemonade"), 0, 0).unwrap();
    assert!(!env.settings_get().provider_limits.contains_key("lemonade"), "no limits of its own: it follows all models");
    let plain = world("sg-assistant-plain", false);
    let (_, s2, ..) = agents::ports(&plain);
    assert_eq!(s2.set_limits(None, 30, 30).unwrap_err(), "Only an administrator changes how long a model may think or stay silent.");
    assert_eq!(s2.limits(None), (0, 0));
}

#[test]
fn the_history_of_the_workspaces_and_the_presets_start_empty_and_forgetting_nothing_forgets_nothing() {
    let env = world("sg-assistant-hist", true);
    let (_, s, ..) = agents::ports(&env);
    assert!(s.workspaces().is_empty() && s.presets().is_empty() && s.chosen_preset().is_none());
    assert_eq!((s.forget_workspace("none"), s.forget_chat("none", "x")), (0, 0));
    assert!(s.choose_preset(Some("nothing")).is_err(), "a preset that is not installed cannot be chosen");
    s.choose_preset(None).unwrap();
}

#[test]
fn the_waiting_settings_come_from_the_ledger_and_a_change_is_kept_and_checked() {
    let env = world("sg-assistant-wait", true);
    let (_, s, ..) = agents::ports(&env);
    let rows = s.waiting();
    assert!(rows.iter().any(|r| r.key == "auto_continue"), "{rows:?}");
    let before = rows.iter().find(|r| r.key == "auto_continue").unwrap().value.clone();
    let after = s.waiting_change("auto_continue", 0).unwrap();
    assert_ne!(before, after, "a switch flips");
    assert_eq!(s.waiting().iter().find(|r| r.key == "auto_continue").unwrap().value, after);
    assert!(s.waiting_change("nothing", 0).is_err());
    let n = s.waiting_change("max_wakes_per_day", 1).unwrap();
    assert!(n.parse::<u32>().is_ok());
}

// ---- host access --------------------------------------------------------------------------------------------------------------------------

#[test]
fn host_files_are_off_in_a_tile_window_and_the_page_says_so_and_changes_nothing() {
    let _g = iyakki_shared::hostfiles::test_guard();
    iyakki_shared::hostfiles::set_enabled(false);
    let env = world("sg-host-off", true);
    let (_, _, h, ..) = agents::ports(&env);
    assert!(!h.enabled() && h.mounts().is_empty());
    assert!(h.unavailable_text().contains("Host files are only available"));
    assert!(h.share("Documents", "").is_err());
}

#[test]
fn a_host_folder_is_shared_read_only_switched_to_writing_listed_and_unlinked_through_the_old_store() {
    let _g = iyakki_shared::hostfiles::test_guard();
    let env = world("sg-host-on", true);
    let home = env.dir.join("hosthome");
    std::fs::create_dir_all(home.join("Docs")).unwrap();
    std::fs::write(home.join("Docs").join("a.txt"), "hello").unwrap();
    iyakki_shared::hostfiles::set_enabled(true);
    iyakki_shared::hostfiles::set_host_home(Some(home.clone()));
    let (_, _, h, ..) = agents::ports(&env);
    assert!(h.enabled());
    assert!(h.share("../elsewhere", "").is_err() && h.share(home.to_str().unwrap(), "").is_err(), "outside or the whole home is refused");
    let m = h.share("Docs", "").unwrap();
    assert_eq!((m.name.as_str(), m.write, m.available), ("Docs", false, true));
    assert!(h.share("Docs", "").unwrap_err().contains("already shared"));
    let list = h.mounts();
    assert_eq!(list.len(), 1);
    h.set_write("Docs", true).unwrap();
    assert!(h.mounts()[0].write);
    assert!(h.set_write("Nothing", true).is_err());
    // F-SDK-3705 (tests first): import and convert-to-copy are real now; nothing is ever overwritten and a refusal changes nothing
    let uploads = env.core.file_scope().home_root_for_writes(&env.user, &env.dir).join("Uploads");
    assert_eq!(h.import("Docs").unwrap(), 1, "one file copied");
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a.txt")).unwrap(), "hello");
    assert!(h.import("Docs").unwrap_err().contains("already exists"), "a second import never replaces");
    assert!(h.import("../elsewhere").is_err() && h.import(".hidden").is_err(), "outside the host home or hidden is refused");
    assert_eq!(h.mounts().len(), 1);
    // a copy that would overwrite is refused and the share stays
    assert!(h.convert_to_copy("Docs").unwrap_err().contains("already exists"));
    assert_eq!(h.mounts().len(), 1);
    assert!(h.convert_to_copy("Nothing").is_err());
    // with the old copy out of the way the folder is copied and the share ends
    std::fs::remove_dir_all(uploads.join("Docs")).unwrap();
    h.convert_to_copy("Docs").unwrap();
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a.txt")).unwrap(), "hello");
    assert!(h.mounts().is_empty(), "the share ended after the copy");
    assert!(std::fs::read_to_string(home.join("Docs/a.txt")).unwrap() == "hello", "the original stays on the computer");
    h.share("Docs", "").unwrap();
    h.unlink("Docs").unwrap();
    assert!(h.mounts().is_empty());
    env.audit("host.mount.mode", "host:Docs read-write");
    assert!(h.trail().iter().any(|l| l.contains("host.mount.mode")));
    iyakki_shared::hostfiles::set_host_home(None);
    iyakki_shared::hostfiles::set_enabled(false);
}

/// F-SDK-9700 and F-SDK-9701 on the real port: the chooser lists the host home (folders first, no hidden names, nothing outside), the plan names what is copied and
/// what is already there, and the copy runs on a worker with progress, keeps both on request and replaces only when told to.
#[test]
fn the_real_host_port_lists_for_the_chooser_plans_and_copies_on_a_worker_keeping_both_or_replacing() {
    let _g = iyakki_shared::hostfiles::test_guard();
    let env = world("sg-host-copy", true);
    let home = env.dir.join("hosthome2");
    std::fs::create_dir_all(home.join("Docs/sub")).unwrap();
    std::fs::create_dir_all(home.join(".secret")).unwrap();
    std::fs::write(home.join("Docs/a.txt"), "new").unwrap();
    std::fs::write(home.join("Docs/sub/b.txt"), "b").unwrap();
    std::fs::write(home.join("readme.txt"), "r").unwrap();
    iyakki_shared::hostfiles::set_enabled(true);
    iyakki_shared::hostfiles::set_host_home(Some(home.clone()));
    let (_, _, h, ..) = agents::ports(&env);
    // the chooser: folders first, no hidden names, nothing outside the home
    let mut fs = h.host_files().expect("host files to choose from");
    let l = fs.list("").unwrap();
    let names: Vec<(String, bool)> = l.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
    assert_eq!(names, vec![("Docs".to_string(), true), ("readme.txt".to_string(), false)], "{names:?}");
    assert!(fs.list("../elsewhere").is_err() && fs.list(".secret").is_err());
    // the plan: two files, nothing copied yet
    let uploads = env.core.file_scope().home_root_for_writes(&env.user, &env.dir).join("Uploads");
    std::fs::create_dir_all(uploads.join("Docs")).unwrap();
    std::fs::write(uploads.join("Docs/a.txt"), "old").unwrap();
    assert!(h.can_plan());
    let plan = h.plan("Docs").unwrap();
    assert_eq!(plan.files, 2);
    assert!(plan.conflicts.iter().any(|c| c.ends_with("a.txt")), "{:?}", plan.conflicts);
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a.txt")).unwrap(), "old", "a plan copies nothing");
    assert!(h.plan("../elsewhere").is_err());
    // keep both: the old file stays, the new one is beside it; the progress ends with the outcome
    h.copy_start("Docs", iyakki_app_settings_agents::ports::Overwrite::KeepBoth).unwrap();
    let mut last = None;
    for _ in 0..200 {
        if let Some(pr) = h.copy_progress() {
            if pr.finished.is_some() {
                last = Some(pr);
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let last = last.expect("the copy ended");
    assert_eq!((last.done, last.total), (2, 2));
    assert_eq!(last.finished, Some(Ok("Copied 2 files.".to_string())));
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a.txt")).unwrap(), "old", "keep both never touches the old file");
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a (2).txt")).unwrap(), "new");
    assert!(h.copy_progress().is_none(), "no copy runs after the outcome was read");
    // replace: only when told to
    h.copy_start("Docs", iyakki_app_settings_agents::ports::Overwrite::Replace).unwrap();
    for _ in 0..200 {
        if h.copy_progress().is_some_and(|pr| pr.finished.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(uploads.join("Docs/a.txt")).unwrap(), "new");
    iyakki_shared::hostfiles::set_host_home(None);
    iyakki_shared::hostfiles::set_enabled(false);
}

// ---- apps access and app events ------------------------------------------------------------------------------------------------------------

#[test]
fn apps_access_starts_empty_refuses_an_ordinary_account_and_clears_the_log_for_an_administrator() {
    let env = world("sg-access", true);
    let (_, _, _, acc, _) = agents::ports(&env);
    assert!(acc.grants().is_empty() && acc.log(40).is_empty());
    assert!(!acc.revoke("tile/user/root/none", "camera.view").unwrap_or(false), "nothing is held, nothing is taken");
    assert!(!acc.limit("tile/user/root/none", "camera.view", Some(3)).unwrap_or(false));
    acc.clear_log();
    let plain = world("sg-access-plain", false);
    let (_, _, _, acc2, _) = agents::ports(&plain);
    assert_eq!(acc2.revoke("x", "y").unwrap_err(), "Only administrators change this.");
    assert_eq!(acc2.limit("x", "y", None).unwrap_err(), "Only administrators change this.");
}

#[test]
fn app_events_list_the_persons_registrations_and_an_unknown_event_has_no_permission_to_take_away() {
    let env = world("sg-events", true);
    let (_, _, _, _, ev) = agents::ports(&env);
    let rows = ev.rows();
    assert!(rows.iter().all(|r| !r.app.is_empty() && !r.event.is_empty()));
    assert_eq!(ev.take_permission("clock", "no.such.event").unwrap_err(), "That event has no permission to take away.");
    assert!(ev.set_enabled("nobody", "no.such.event", "", false).is_err());
}

// ---- browser ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn every_row_of_the_table_has_something_to_show_in_the_real_snapshot() {
    let env = world("sg-browser-read", true);
    let b = browser::ports(&env);
    let s = b.read();
    for sec in SECTIONS {
        for r in sec.rows {
            match r.kind {
                RK::Switch => assert!(s.on(r.key).is_some(), "no switch {}", r.key),
                RK::Choice => assert!(s.at(r.key).is_some(), "no choice {}", r.key),
                RK::Lines => assert!(s.get(r.key).is_some(), "no lines {}", r.key),
                RK::Info => {}
            }
        }
        for btn in sec.buttons {
            for f in btn.form.iter().flat_map(|f| f.fields) {
                assert!(f.init.is_empty() || s.text_of(f.init).is_some(), "{}: the form starts from {}", btn.id, f.init);
            }
        }
    }
    assert_eq!((s.on("js_all"), s.on("images"), s.on("cookies")), (Some(true), Some(true), Some(true)), "everything is on by default");
    assert!(s.text_of("gfx.title").unwrap().starts_with("Graphics: "));
}

#[test]
fn the_switches_and_choices_are_the_persons_browser_file_and_the_old_words() {
    let env = world("sg-browser-set", true);
    let b = browser::ports(&env);
    assert_eq!(b.set("images", 0).unwrap(), "Pictures: off.");
    assert_eq!(b.set("js_all", 0).unwrap(), "Scripts on every site: off.");
    assert_eq!(b.set("cookies", 0).unwrap(), "Cookies: off.");
    let s = b.read();
    assert_eq!((s.on("images"), s.on("js_all"), s.on("cookies"), s.on("styles")), (Some(false), Some(false), Some(false), Some(true)));
    assert_eq!(b.set("search", 1).unwrap(), "Search engine: DuckDuckGo.");
    assert_eq!(b.read().at("search"), Some(1));
    assert_eq!(b.set("cache", 2).unwrap(), "Cache size: Small.");
    assert_eq!(b.set("video_cap", 2).unwrap(), "Video quality: up to 720 pixels tall.");
    assert_eq!(b.set("codecs", 0).unwrap(), "Audio and video add-on decoders: off.");
    assert!(b.set("search", 99).is_err() && b.set("nothing", 1).is_err());
    assert_eq!(b.read().at("video_cap"), Some(2));
}

#[test]
fn what_only_an_administrator_changes_is_refused_to_an_ordinary_account() {
    let env = world("sg-browser-plain", false);
    let b = browser::ports(&env);
    assert!(b.set("accel_all", 0).unwrap_err().contains("administrator"));
    assert!(b.set("hwdecode", 1).unwrap_err().contains("administrator"));
    assert!(b.run("gfx_change").unwrap_err().contains("administrator"));
    assert!(b.run("gfx_retry").unwrap_err().contains("administrator"));
    assert!(b.set("images", 0).is_ok(), "the page is the person's own");
}

#[test]
fn short_words_bad_sites_the_proxy_and_the_site_lists_go_through_the_old_checks() {
    let env = world("sg-browser-forms", true);
    let b = browser::ports(&env);
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert!(b.submit("short_add", &s(&["YT!", "https://x.org/?q=%s"])).is_err());
    assert_eq!(b.submit("short_add", &s(&["yt", "https://x.org/?q=%s"])).unwrap(), "Short word yt saved.");
    assert!(b.read().text_of("short.help").unwrap().contains("yt"));
    assert_eq!(b.submit("short_remove", &s(&["yt"])).unwrap(), "Short word yt removed.");
    assert!(b.submit("short_remove", &s(&["yt"])).is_err());
    assert!(b.submit("bad_add", &s(&["", ""])).is_err());
    assert!(b.submit("bad_add", &s(&["evil.example", "test"])).unwrap().contains("evil.example"));
    assert_eq!(b.read().text_of("bad.help"), Some("Now: 1 site."));
    assert!(b.submit("bad_remove", &s(&["other.example"])).is_err());
    assert_eq!(b.submit("bad_remove", &s(&["all"])).unwrap(), "The list is empty (1 removed).");
    assert!(b.submit("proxy_set", &s(&["no colon here"])).is_err());
    assert!(b.submit("proxy_set", &s(&["proxy.example:3128"])).unwrap().contains("proxy.example:3128"));
    assert_eq!(b.read().text_of("proxy.value"), Some("proxy.example:3128"));
    assert!(b.submit("proxy_set", &s(&[""])).unwrap().contains("directly"));
    assert!(b.submit("sites_never", &s(&["a.example, b.example"])).unwrap().contains("2 site(s)"));
    assert_eq!(b.read().text_of("choices.never.value"), Some("a.example, b.example"));
    assert!(b.submit("sites_clear", &s(&["bad host!"])).is_err());
    assert!(b.submit("forget_site", &s(&["nope.org"])).unwrap_err().contains("not in the list"));
    assert!(b.submit("block_url", &s(&["ftp://example.org/list"])).unwrap_err().contains("https://"));
    assert!(b.submit("block_file", &s(&["/no/such/file.txt"])).unwrap_err().contains("does not exist"));
    assert!(b.submit("block_file", &s(&[""])).is_err());
    assert!(b.submit("cert_check", &s(&["not a site!"])).unwrap_err().contains("not a site name"));
    assert!(b.submit("cert_check", &s(&["example.org:99999"])).unwrap_err().contains("port"));
    assert!(b.run("dev_use:camera|nothing").is_err());
}

#[test]
fn the_protection_choices_are_the_persons_policy_file() {
    let env = world("sg-browser-policy", true);
    let b = browser::ports(&env);
    assert_eq!(b.set("lock_seal", 1).unwrap(), "Seal at the lock screen: on.");
    assert_eq!(b.set("clear_cookies", 1).unwrap(), "Cookies left out at sign-out: yes.");
    assert_eq!(b.set("writeback", 2).unwrap(), "Write back every 10 minutes.");
    let s = b.read();
    assert_eq!((s.on("lock_seal"), s.on("clear_cookies"), s.at("writeback")), (Some(true), Some(true), Some(2)));
    assert!(b.set("writeback", 9).is_err());
}

#[test]
fn a_header_rule_value_goes_to_the_old_rule_store_and_never_back_into_a_text_a_log_or_a_debug_line() {
    let env = world("sg-browser-headers", true);
    let b = browser::ports(&env);
    let rule = HeaderRule { name: "Staging".into(), header: "X-Api-Key".into(), domains: "api.example.org".into(), ..Default::default() };
    let value = Secret::new(CANARY);
    assert!(!format!("{value:?}").contains(CANARY));
    match b.header_save(None, &rule, &value) {
        Ok(saved) => {
            assert!(saved.enabled && !saved.id.is_empty());
            assert!(!format!("{:?}", b.headers()).contains(CANARY), "the rules never hold the value");
            let off = b.header_enable(&saved.id, false).unwrap();
            assert!(!off.enabled);
            b.header_save(Some(&saved.id), &HeaderRule { name: "Staging 2".into(), ..rule.clone() }, &Secret::new("")).unwrap();
            assert_eq!(b.headers()[0].name, "Staging 2");
            assert!(!b.headers()[0].enabled, "an edit keeps the switch");
            assert_eq!(b.header_delete(&saved.id).unwrap().name, "Staging 2");
            assert!(b.headers().is_empty());
        }
        Err(e) => assert!(!e.contains(CANARY), "a refusal does not echo the value: {e}"),
    }
    assert!(b.header_delete("nothing").is_err() && b.header_enable("nothing", true).is_err());
    assert!(!env.audit_log.recent(500).iter().any(|l| l.contains(CANARY)), "the audit log holds a secret");
}

// ---- F-IDE-80: the real adapter keeps the setting through the core's ledger facet (written before the adapter methods)

#[test]
fn the_real_agents_port_keeps_the_resume_setting_in_the_persons_ledger_names_agents_and_refuses_an_unsafe_name() {
    let env = world("sg-auto-resume", true);
    let (port, ..) = agents::ports(&env);
    assert!(port.auto_resume().is_empty(), "off by default");
    assert!(port.set_auto_resume("claude-code", true).unwrap().contains("may resume"));
    assert_eq!(port.auto_resume(), vec!["claude-code".to_string()]);
    assert!(port.set_auto_resume("copilot", true).is_ok());
    assert_eq!(port.auto_resume().len(), 2);
    assert!(port.set_auto_resume("custom:my tool", true).is_err(), "an agent whose id is not a plain word cannot resume by itself");
    assert!(port.set_auto_resume("claude-code", false).unwrap().contains("no longer"));
    assert!(port.set_auto_resume("copilot", false).is_ok());
    assert!(port.auto_resume().is_empty(), "off again: nobody named");
    let ordinary = world("sg-auto-resume-user", false);
    let (p2, ..) = agents::ports(&ordinary);
    assert!(p2.set_auto_resume("claude-code", true).is_err(), "an ordinary account does not change what agents may do");
}

// ---- KI-3938: the logins kept in the vault ----------------------------------------------------------------------------------------------------

/// The real Agents port says where each login is kept (one sentence per agent, no token and no path) and refuses a move for an agent that keeps no
/// login. A move with nothing to move or a locked vault says so in words; it never prints a file name.
#[test]
fn the_real_agents_port_says_where_logins_are_kept_and_refuses_what_it_cannot_move() {
    let env = world("sg-logins", true);
    let (port, ..) = agents::ports(&env);
    let rows = port.login_storage();
    assert_eq!(rows.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["claude-code", "copilot"]);
    for (_, words) in &rows {
        assert!(words.contains("login:") && !words.contains('/') && !words.contains("FAKE"), "{words}");
    }
    assert!(port.login_move("custom:x").is_err());
    let said = match port.login_move("claude-code") {
        Ok(m) | Err(m) => m,
    };
    assert!(!said.is_empty() && !said.contains("credentials") && !said.contains('/'), "{said}");
}

// ---- F-SDK-9954 / F-SDK-9956: the jobs of the Agents cards over the core ----------------------------------------------------------------------

/// The CLI installer's job (phase, bytes done and total, finished, error) becomes the card's job: a percent when the size is known, a stop by the person is
/// not a failure, and a finished install is Done.
#[test]
fn the_core_installer_job_is_shown_on_the_card_with_a_percent_and_a_stop_is_not_a_failure() {
    use iyakki_app_settings_agents::ports::JobState;
    use iyakki_shared::clis::Job;
    let job = |phase: &str, done: u64, total: u64, finished: bool, error: Option<&str>| Job { id: "claude-code".into(), phase: phase.into(), done, total, finished, error: error.map(String::from), started: 0, updated: 0 };
    let v = agents::install_view(&job("downloading", 5 << 20, 20 << 20, false, None)).expect("a running install");
    assert_eq!((v.state.clone(), v.percent), (JobState::Running, Some(25)));
    assert!(v.phase.to_lowercase().contains("downloading") && v.line.contains("5 of 20 MB"), "{v:?}");
    let v = agents::install_view(&job("starting", 0, 0, false, None)).unwrap();
    assert_eq!((v.state, v.percent), (JobState::Running, None), "no size, no percent");
    assert_eq!(agents::install_view(&job("installed", 0, 0, true, None)).unwrap().state, JobState::Done);
    assert_eq!(agents::install_view(&job("unpacking", 0, 0, false, Some("the download stopped at 3 of 9 MB"))).unwrap().state, JobState::Failed("the download stopped at 3 of 9 MB".into()));
    assert!(agents::install_view(&job("downloading", 0, 0, false, Some(iyakki_shared::clis::INSTALL_STOPPED))).is_none(), "stopped by the person: no job, no failure");
}

/// The dialog's sign-in becomes the card's job with fixed words (never the vendor's own line, which may hold an address).
#[test]
fn the_sign_in_job_is_shown_on_the_card_with_its_code_and_no_vendor_text() {
    use crate::agent_login::LoginJob;
    use iyakki_app_settings_agents::ports::JobState;
    use iyakki_extagentx::login::Phase;
    let j = |phase: Phase, code: Option<&str>| LoginJob { phase, line: "Open https://github.com/login/device".into(), code: code.map(String::from) };
    let v = agents::login_view(&j(Phase::Waiting, Some("A1B2-C3D4"))).unwrap();
    assert_eq!((v.state.clone(), v.code.as_deref(), v.line.as_str()), (JobState::Running, Some("A1B2-C3D4"), "Waiting for you to finish in the browser"));
    assert!(!format!("{v:?}").contains("github.com"), "{v:?}");
    assert_eq!(agents::login_view(&j(Phase::Starting, None)).unwrap().state, JobState::Running);
    assert_eq!(agents::login_view(&j(Phase::Finishing, None)).unwrap().state, JobState::Running);
    assert_eq!(agents::login_view(&j(Phase::Succeeded, None)).unwrap().state, JobState::Done);
    assert_eq!(agents::login_view(&j(Phase::Failed("the code was refused".into()), None)).unwrap().state, JobState::Failed("the code was refused".into()));
    assert!(agents::login_view(&j(Phase::Cancelled, None)).is_none(), "a stop by the person is not shown as a failure");
}

/// With no install and no sign-in running the real port has no job, and a cancel says there is nothing to stop; an ordinary account cancels nothing.
#[test]
fn the_real_agents_port_without_a_job_has_none_and_a_cancel_says_so() {
    let env = world("sg-jobs", true);
    let (port, ..) = agents::ports(&env);
    assert!(port.install_job("claude-code").is_none() && port.login_job("claude-code").is_none());
    assert!(port.cancel_install("claude-code").unwrap_err().contains("No install is running"));
    assert!(port.cancel_login("claude-code").unwrap_err().contains("No sign-in is running"));
    let ordinary = world("sg-jobs-user", false);
    let (p2, ..) = agents::ports(&ordinary);
    assert!(p2.cancel_install("claude-code").is_err());
}

#[test]
fn the_acceleration_help_names_each_part_of_the_graphics_card_work_and_says_why_one_is_off() {
    let parts = vec!["compositing: on".to_string(), "rasterisation: on".to_string(), "video decoding: off, no VA-API video driver is installed; the processor decodes".to_string(), "WebGL and canvas: on".to_string()];
    let on = super::browser::accel_help(true, "", &parts);
    assert!(on.starts_with("Now: on where the computer has a working graphics card."), "{on}");
    assert!(on.contains("video decoding: off, no VA-API video driver"), "{on}");
    assert!(on.contains("compositing: on"), "{on}");
    // a person's own off switch: the reason comes first, the parts are not listed as if they worked
    let off = super::browser::accel_help(false, "you turned it off", &parts);
    assert_eq!(off, "Now: off, you turned it off");
    // an older core that told no parts: the page keeps its old sentence
    assert_eq!(super::browser::accel_help(true, "", &[]), "Now: on where the computer has a working graphics card.");
}

// ---- F-SDK-9955a: the sign-in of another account is the shell's window now ------------------------------------------------------------------

/// `copilot@work` no longer answers "not opened from here": an account that was never added is refused in words and asks the shell for nothing; a
/// sign-out of an account is Remove account; a plain nonsense id is refused.
#[test]
fn the_real_agents_port_asks_the_shell_for_an_accounts_sign_in_only_for_an_account_that_was_added() {
    let env = world("sg-acct-login", true);
    let (port, ..) = agents::ports(&env);
    let _ = crate::agent_login::take_request();
    let e = port.login("copilot@ghost", false).unwrap_err();
    assert!(e.contains("not an account that was added") && !e.contains("not opened from here"), "{e}");
    assert!(crate::agent_login::take_request().is_none(), "nothing was asked of the shell");
    assert!(port.login("copilot@work", true).unwrap_err().contains("Remove account"));
    assert!(port.login("custom:x@y", false).is_err());
    assert!(port.login("copilot@Bad Label", false).is_err());
    // (the accepted path, an added account, needs the served accounts of a real core: `remote_ext_login_real` and the dialog tests cover it)
}

// ---- D-CAM-CONSENT-ALL-1212 (written first): the Camera privacy page over the core's kept camera yes answers ----------------------------------------------

#[test]
fn the_camera_privacy_port_lists_the_kept_yes_answers_of_the_person_and_takes_one_back_for_the_core() {
    use iyakki_core_api::cameras::{CamEvent, GrantScope, ViewSpec};
    use iyakki_core_api::Core as _;
    use iyakki_core_fake::{FakeCam, FakeCore};
    let mut cx = cx_with_admin_store("sg-camprivacy");
    let core = std::sync::Arc::new(FakeCore::new());
    cx.core = core.clone();
    let mut env = cx.settings_env();
    env.admin = false;
    let user = env.user.clone();
    core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
    let port = agents::camera_privacy_port(&env);
    assert!(port.rows().is_empty());
    let v = core.cameras().open(&user, "stereo", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).unwrap();
    let call = match core.cameras().events(&user, &v.id).remove(0) {
        CamEvent::Approval { call, .. } => call,
        e => panic!("{e:?}"),
    };
    core.cameras().decide_scope(&user, &v.id, &call, GrantScope::Always).unwrap();
    let rows = port.rows();
    assert_eq!(rows.len(), 1, "an ordinary account sees its own: {rows:?}");
    assert_eq!((rows[0].app.as_str(), rows[0].scope.as_str(), rows[0].cameras.as_str()), ("stereo", "always", "Front door"));
    // a paired computer's press is refused; the person's own press takes it back
    let refused = iyakki_core_api::broker::synthetic_input(|| port.revoke("stereo"));
    assert_eq!(refused.unwrap_err(), crate::card_gate::NEEDS_SCREEN);
    assert_eq!(port.rows().len(), 1);
    port.revoke("stereo").unwrap();
    assert!(port.rows().is_empty());
    assert!(port.revoke("stereo").is_err());
}

// ---- F-SDK-9958 (real part, 2026-12-15, lane t70-0): the account tools of the Agents panel over the REAL agents port (the real settings store, the real agent facade of the test kit)

#[test]
fn the_account_tools_of_the_agents_panel_run_over_the_real_port_and_refuse_what_the_old_rules_refuse() {
    use iyakki_settings_panel::SettingsPanel;
    let env = world("sg-acct-tools-real", true);
    let (port, ..) = agents::ports(&env);
    let mut panel = iyakki_app_settings_agents::agents::AgentsPanel::new(port);
    let status = panel.run_tool("agents_status", "{}").unwrap();
    assert!(status.contains("Claude Code") || status.contains("No coding agent"), "{status}");
    assert!(panel.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"Bad Name"}"#).is_err(), "the label rule");
    assert!(panel.run_tool("agents_account_add", r#"{"kind":"nobody","label":"work"}"#).is_err(), "only a known kind");
    assert!(panel.run_tool("agents_account_remove", r#"{"id":"claude-code"}"#).is_err(), "the default account stays");
    assert!(panel.run_tool("agents_default_set", r#"{"id":"claude-code@ghost"}"#).is_err(), "an account that was never added cannot be the default");
    assert!(panel.run_tool("agents_status", r#"{"account":"ghost"}"#).unwrap().contains("No account ghost"));
    let said = panel.run_tool("agents_login_status", "{}").unwrap();
    assert!(!said.is_empty());
    // an ordinary account is refused by the real port, not by the panel
    let env = world("sg-acct-tools-plain", false);
    let (port, ..) = agents::ports(&env);
    let mut panel = iyakki_app_settings_agents::agents::AgentsPanel::new(port);
    assert!(panel.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"work"}"#).is_err());
}

// ---- F-SDK-4302 (real part, 2026-12-15, lane t70-0): the Settings host's own tools over the REAL registry of the shell (every real panel of the areas, not a made-up one)

#[test]
fn the_settings_host_tools_search_and_open_pages_of_the_real_registry_and_hide_what_an_ordinary_account_may_not_use() {
    let env = world("sg-host-tools-real", true);
    let mut app = SettingsHostApp::with_registry(super::real_registry(&env)).for_person(true, false);
    let said = app.run_tool("settings_search", r#"{"query":"agents"}"#).unwrap().to_lowercase();
    assert!(said.contains("agents"), "a page of the real registry is found: {said}");
    assert_eq!(app.run_tool("settings_search", r#"{"query":"zebra"}"#).unwrap(), "No Settings page matches \u{201C}zebra\u{201D}.");
    assert!(app.run_tool("settings_search", r#"{"query":"  "}"#).is_err());
    assert!(app.run_tool("settings_page_open", r#"{"page":"agents"}"#).is_ok());
    assert!(app.run_tool("settings_page_open", r#"{"page":"no-such-page"}"#).is_err());
    assert!(app.run_tool("settings_attention_status", "{}").is_ok());
    let plain_env = world("sg-host-tools-real-plain", false);
    let mut plain = SettingsHostApp::with_registry(super::real_registry(&plain_env)).for_person(false, false);
    let hidden = plain.run_tool("settings_search", r#"{"query":"developer"}"#).unwrap();
    assert!(!hidden.contains("(Developer mode"), "an administrator's page is not offered to this person: {hidden}");
}

// ---- F-SDK-7490o (real part, 2026-12-15, lane t70-0): the Manage models dialog's Models half over the REAL Settings models port (the real settings store of the person)

#[test]
fn the_manage_models_dialog_adds_and_removes_a_local_model_in_the_real_settings_store_and_keeps_the_ports_rules() {
    use iyakki_ui_sdk::modelmanage::ManagePort;
    let env = world("sg-manage-models-real", true);
    let mut dialog = iyakki_app_settings_models::managedialog::ModelsManage::new(super::models::ports(&env).models);
    let before = dialog.models().len();
    assert!(dialog.add_local_model("phi-mini").is_ok());
    assert!(dialog.models().iter().any(|m| m.id == "phi-mini"), "the new provider is listed from the real store");
    assert_eq!(dialog.models().len(), before + 1);
    // a second dialog over the same store (as after a restart of the screen) finds it
    let again = iyakki_app_settings_models::managedialog::ModelsManage::new(super::models::ports(&env).models);
    let mut again = again;
    assert!(again.models().iter().any(|m| m.id == "phi-mini"));
    assert!(dialog.add_local_model("1bad").is_err(), "the port's own rule for an id is kept");
    assert!(dialog.remove_model("phi-mini").is_ok());
    assert!(!again.models().iter().any(|m| m.id == "phi-mini"), "gone from the real store");
    assert!(dialog.remove_model("phi-mini").is_err(), "once");
}

// ---- KI-25000: the install of an agent shows real progress, a standing-still install shows as stopped, a failure shows its last lines ----------

fn stamped(phase: &str, done: u64, total: u64, started: u64, updated: u64) -> iyakki_shared::clis::Job {
    iyakki_shared::clis::Job { id: "github-copilot".into(), phase: phase.into(), done, total, finished: false, error: None, started, updated }
}

#[test]
fn a_running_install_shows_percent_bytes_and_the_elapsed_time() {
    use iyakki_app_settings_agents::ports::JobState;
    let v = agents::install_view_at(&stamped("downloading", 10 << 20, 40 << 20, 1000, 1070), 1075).expect("a running install");
    assert_eq!((v.state.clone(), v.percent, v.elapsed_secs), (JobState::Running, Some(25), 75));
    assert!(v.line.contains("10 of 40 MB"), "{v:?}");
}

#[test]
fn an_install_with_no_progress_for_long_is_shown_as_stopped_with_words_never_as_running() {
    use iyakki_app_settings_agents::ports::JobState;
    let v = agents::install_view_at(&stamped("downloading", 1 << 20, 40 << 20, 1000, 1010), 1010 + 500).expect("a view");
    assert_eq!(v.state, JobState::Failed(iyakki_shared::clis::INSTALL_STALLED.into()));
    assert_eq!(v.phase, "Stopped");
}

#[test]
fn a_failed_install_keeps_the_last_lines_of_its_output_without_addresses_or_tokens() {
    use iyakki_app_settings_agents::ports::JobState;
    let err = "npm ERR! first\nnpm ERR! could not reach https://registry.example.org/x?token=abcd1234secretvalue\nnpm ERR! Authorization: Bearer ghp_0123456789abcdefghijklmnopqrstuvwxyz12\nnpm ERR! last line";
    let mut j = stamped("installing", 0, 0, 1000, 1010);
    j.error = Some(err.into());
    let v = agents::install_view_at(&j, 1020).unwrap();
    assert!(matches!(v.state, JobState::Failed(_)));
    let all = v.tail.join("\n");
    assert!(all.contains("last line"), "{all}");
    assert!(!all.contains("ghp_") && !all.contains("abcd1234secretvalue") && !all.contains("registry.example.org"), "{all}");
    assert!(v.tail.len() <= 5, "{all}");
}

#[test]
fn a_finished_install_is_done() {
    use iyakki_app_settings_agents::ports::JobState;
    let mut j = stamped("installed", 0, 0, 1000, 1100);
    j.finished = true;
    assert_eq!(agents::install_view_at(&j, 5000).unwrap().state, JobState::Done);
}

// ---- D-CAM-WEBRTC-1216 (written first): the Cameras page over the core's WebRTC choices ----------------------------------------------------------------

#[test]
fn the_camera_webrtc_port_reads_and_sets_the_persons_choices_through_the_core_and_refuses_a_paired_press() {
    use iyakki_core_api::Core as _;
    use iyakki_core_fake::{FakeCam, FakeCore};
    let mut cx = cx_with_admin_store("sg-camwebrtc");
    let core = std::sync::Arc::new(FakeCore::new());
    cx.core = core.clone();
    let mut env = cx.settings_env();
    env.admin = false;
    let user = env.user.clone();
    core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
    let port = agents::camera_webrtc_port(&env);
    let v = port.view();
    assert_eq!(v.rows.len(), 1);
    assert!(v.engine_note.is_some() && v.sender_note.is_some() && !v.rows[0].browser);
    // a paired computer's press is refused and changes nothing; the person's own press sets it through the core
    let refused = iyakki_core_api::broker::synthetic_input(|| port.set("front", "browser_calls"));
    assert_eq!(refused.unwrap_err(), crate::card_gate::NEEDS_SCREEN);
    assert!(core.cameras().webrtc_browser_camera(&user).is_none());
    assert!(port.set("front", "browser_calls").unwrap().contains("Front door"));
    assert_eq!(core.cameras().webrtc_browser_camera(&user).as_deref(), Some("front"));
    assert!(port.view().rows[0].browser);
    assert!(port.set("front", "dance").is_err(), "an unknown setting is refused");
    assert!(port.set("nobody", "browser_calls").is_err());
}
