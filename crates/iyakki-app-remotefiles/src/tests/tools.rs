//! The chat tools of the Remote files app (F-SDK-922): which tools ask, that each one does what its button does and no more, that a tool never replaces
//! a file, never answers the server's identity card and never sends a secret, and what is said when the manager is not there. A submodule of the app's
//! tests: the helpers are the parent's.

use super::*;
use crate::tool_specs;

fn call(a: &mut T, tool: &str, args: &str) -> Result<String, String> {
    a.run_tool(tool, args)
}

#[test]
fn the_tools_that_touch_the_network_or_change_something_ask_and_the_reads_do_not() {
    let specs = tool_specs();
    let names: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        names,
        [
            ("remotefiles_connections", false),
            ("remotefiles_status", false),
            ("remotefiles_transfers", false),
            ("remotefiles_disconnect", false),
            ("remotefiles_connect", true),
            ("remotefiles_open", true),
            ("remotefiles_download", true),
            ("remotefiles_upload", true),
            ("remotefiles_mkdir", true),
            ("remotefiles_rename", true),
            ("remotefiles_delete", true),
            ("remotefiles_transfer_control", true),
        ]
    );
    assert!(!specs.iter().any(|t| t.name.contains("trust") || t.name.contains("forget") || t.name.contains("password")), "the identity and the secrets are the person's, on screen");
}

#[test]
fn the_reads_list_the_saved_connections_without_a_secret_and_say_where_the_screen_is() {
    let mem = saved_server();
    let mut a = app(&mem);
    let l = call(&mut a, "remotefiles_connections", "{}").unwrap();
    assert!(l.contains("nas") && l.contains("SFTP") && l.contains("nas.lan") && l.contains("amy"), "{l}");
    assert!(call(&mut a, "remotefiles_status", "{}").unwrap().contains("Not connected"));
    assert_eq!(call(&mut a, "remotefiles_transfers", "{}").unwrap(), "No transfer.");
    let mem = MemRemote::new();
    let mut a = app(&mem);
    assert_eq!(call(&mut a, "remotefiles_connections", "{}").unwrap(), "No connection is saved.");
}

#[test]
fn connecting_opens_the_server_but_the_identity_card_is_left_to_the_person() {
    let mem = saved_server();
    let mut a = app(&mem);
    let r = call(&mut a, "remotefiles_connect", r#"{"name":"nas"}"#).unwrap();
    assert!(r.contains("SHA256:abc") && r.contains("person"), "{r}");
    assert!(a.on_card().is_some() && !a.connected() && mem.pinned().is_none(), "a tool never trusts a server");
    // the card is a question on screen: the tool cannot go on until it is answered
    assert!(call(&mut a, "remotefiles_open", r#"{"dir":"/docs"}"#).unwrap_err().contains("question"));
    key(&mut a, UiKey::Esc);
    // trusted before: it connects at once
    mem.pin(Some("SHA256:abc"));
    let r = call(&mut a, "remotefiles_connect", r#"{"name":"nas"}"#).unwrap();
    assert!(a.connected() && r.contains("Connected") && r.contains("4 entries"), "{r}");
    assert!(call(&mut a, "remotefiles_connect", r#"{"name":"nas"}"#).unwrap_err().contains("already"));
    assert!(call(&mut a, "remotefiles_status", "{}").unwrap().contains("nas"));
}

#[test]
fn a_changed_identity_and_an_unknown_name_are_refused_in_words() {
    let mem = saved_server();
    mem.pin(Some("SHA256:old"));
    let mut a = app(&mem);
    let r = call(&mut a, "remotefiles_connect", r#"{"name":"nas"}"#).unwrap_err();
    assert!(r.to_lowercase().contains("refused") && r.contains("different"), "{r}");
    assert!(!a.connected() && mem.forgotten().is_empty(), "a tool never forgets a pinned identity");
    key(&mut a, UiKey::Esc);
    assert!(call(&mut a, "remotefiles_connect", r#"{"name":"nope"}"#).unwrap_err().contains("no saved connection"));
    assert!(call(&mut a, "remotefiles_connect", "{}").unwrap_err().contains("name"));
}

#[test]
fn a_folder_is_opened_and_listed_and_the_way_up_stays_inside_the_server() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    let r = call(&mut a, "remotefiles_open", r#"{"dir":"/docs"}"#).unwrap();
    assert!(r.contains("/docs") && r.contains("readme.md"), "{r}");
    assert_eq!(a.path(), "/docs");
    let r = call(&mut a, "remotefiles_open", r#"{"dir":"/nowhere"}"#).unwrap_err();
    assert!(r.contains("no such folder"), "{r}");
    let r = call(&mut a, "remotefiles_open", r#"{"dir":"/docs/../.."}"#).unwrap();
    assert!(r.starts_with("/ "), "{r}");
    let s = call(&mut a, "remotefiles_status", "{}").unwrap();
    assert!(s.contains("Connected to nas") && s.contains("docs") && s.contains("zeta.txt"), "{s}");
}

#[test]
fn the_tools_that_need_a_server_say_so_when_there_is_none() {
    let mem = saved_server();
    let mut a = app(&mem);
    for (t, args) in [("remotefiles_open", r#"{"dir":"/"}"#), ("remotefiles_download", r#"{"name":"zeta.txt"}"#), ("remotefiles_upload", r#"{"path":"Documents/report.txt"}"#), ("remotefiles_mkdir", r#"{"name":"x"}"#), ("remotefiles_rename", r#"{"from":"a","to":"b"}"#), ("remotefiles_delete", r#"{"name":"a"}"#)] {
        let e = call(&mut a, t, args).unwrap_err();
        assert!(e.contains("Not connected"), "{t}: {e}");
    }
    assert!(mem.jobs().is_empty() && mem.started().is_empty());
}

#[test]
fn a_download_follows_the_rules_of_the_button_and_never_replaces() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    let r = call(&mut a, "remotefiles_download", r#"{"name":"zeta.txt"}"#).unwrap();
    assert!(r.contains("Downloading zeta.txt"), "{r}");
    let s = mem.started();
    assert_eq!(s.len(), 1);
    assert!(s[0].download && s[0].remote == "/zeta.txt" && s[0].local.ends_with("Downloads/zeta.txt") && !s[0].overwrite, "{:?}", s[0]);
    assert!(call(&mut a, "remotefiles_download", r#"{"name":"docs"}"#).unwrap_err().contains("folders are not downloaded"));
    assert!(call(&mut a, "remotefiles_download", r#"{"name":"missing.bin"}"#).unwrap_err().contains("no file called"));
    assert!(call(&mut a, "remotefiles_download", "{}").unwrap_err().contains("name"));
    // into a chosen folder
    call(&mut a, "remotefiles_download", r#"{"name":"alpha.bin","dir":"Documents"}"#).unwrap();
    assert!(mem.started()[1].local.ends_with("Documents/alpha.bin"));
}

#[test]
fn an_upload_sends_a_file_of_the_persons_and_never_replaces_one_on_the_server() {
    let mem = MemRemote::new();
    mem.put_local("Documents/new.txt", "fresh");
    mem.put_local("Documents/zeta.txt", "same name");
    let mut a = browsing(&mem);
    let r = call(&mut a, "remotefiles_upload", r#"{"path":"Documents/new.txt"}"#).unwrap();
    assert!(r.contains("Upload queued"), "{r}");
    let s = mem.started();
    assert!(!s[0].download && s[0].remote == "/new.txt" && s[0].local == "Documents/new.txt" && !s[0].overwrite, "{:?}", s[0]);
    let e = call(&mut a, "remotefiles_upload", r#"{"path":"Documents/zeta.txt"}"#).unwrap_err();
    assert!(e.contains("already") && e.contains("never replaces"), "{e}");
    assert_eq!(mem.started().len(), 1, "nothing was queued for the name that exists");
    assert!(a.dialog_text().is_empty(), "a tool opens no question on the screen");
    assert!(call(&mut a, "remotefiles_upload", "{}").unwrap_err().contains("path"));
}

#[test]
fn a_new_folder_a_rename_and_a_delete_do_what_the_buttons_do_with_plain_names_only() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    call(&mut a, "remotefiles_mkdir", r#"{"name":"photos"}"#).unwrap();
    assert!(a.names().contains(&"photos".to_string()), "{:?}", a.names());
    assert!(call(&mut a, "remotefiles_mkdir", r#"{"name":"../escape"}"#).unwrap_err().contains("a name, not a path"));
    call(&mut a, "remotefiles_rename", r#"{"from":"zeta.txt","to":"omega.txt"}"#).unwrap();
    assert!(a.names().contains(&"omega.txt".to_string()) && !a.names().contains(&"zeta.txt".to_string()));
    assert!(call(&mut a, "remotefiles_rename", r#"{"from":"omega.txt","to":"a/b"}"#).unwrap_err().contains("a name, not a path"));
    assert!(call(&mut a, "remotefiles_rename", r#"{"from":"ghost","to":"x"}"#).unwrap_err().contains("no entry called"));
    let r = call(&mut a, "remotefiles_delete", r#"{"name":"omega.txt"}"#).unwrap();
    assert!(r.contains("deleted"), "{r}");
    assert!(!a.names().contains(&"omega.txt".to_string()));
    assert!(call(&mut a, "remotefiles_delete", r#"{"name":"../../etc"}"#).unwrap_err().contains("a name, not a path"));
    let jobs = mem.jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::Delete(_, p, false) if p == "/omega.txt")), "{jobs:?}");
}

#[test]
fn a_tool_waits_for_a_slow_server_and_says_so() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    mem.hold(true);
    let r = call(&mut a, "remotefiles_mkdir", r#"{"name":"later"}"#).unwrap();
    assert!(r.contains("not answered"), "{r}");
    assert!(call(&mut a, "remotefiles_open", r#"{"dir":"/"}"#).unwrap_err().contains("waiting"));
    mem.hold(false);
    tick(&mut a);
    assert!(a.names().contains(&"later".to_string()));
}

#[test]
fn the_queue_is_read_and_one_transfer_is_cancelled_resumed_or_the_finished_ones_cleared() {
    let mem = MemRemote::new();
    mem.set_transfers(vec![transfer(1, State::Running, 50, 100, ""), transfer(2, State::Failed, 10, 100, "connection lost"), transfer(3, State::Done, 100, 100, "")]);
    let mut a = browsing(&mem);
    let r = call(&mut a, "remotefiles_transfers", "{}").unwrap();
    assert!(r.contains("1 Download f1.bin") && r.contains("failed: connection lost") && r.contains("done"), "{r}");
    call(&mut a, "remotefiles_transfer_control", r#"{"id":1,"op":"cancel"}"#).unwrap();
    assert_eq!(mem.cancelled(), [1]);
    assert!(call(&mut a, "remotefiles_transfer_control", r#"{"id":1,"op":"resume"}"#).unwrap_err().contains("failed or cancelled"));
    call(&mut a, "remotefiles_transfer_control", r#"{"id":2,"op":"resume"}"#).unwrap();
    assert_eq!(mem.retried(), [2]);
    call(&mut a, "remotefiles_transfer_control", r#"{"op":"clear"}"#).unwrap();
    assert!(mem.cleared());
    assert!(call(&mut a, "remotefiles_transfer_control", r#"{"id":9,"op":"cancel"}"#).unwrap_err().contains("no transfer 9"));
    assert!(call(&mut a, "remotefiles_transfer_control", r#"{"id":2,"op":"replace"}"#).unwrap_err().contains("cancel, resume or clear"), "replacing is the person's, on screen");
}

#[test]
fn disconnect_closes_the_session_and_a_missing_manager_is_said_in_words() {
    let mem = MemRemote::new();
    let mut a = browsing(&mem);
    assert!(call(&mut a, "remotefiles_disconnect", "{}").unwrap().contains("Disconnected"));
    assert!(!a.connected() && mem.closed() == [7]);
    assert!(call(&mut a, "remotefiles_disconnect", "{}").unwrap().contains("Not connected"));
    let mut off = T::of(RemoteFilesApp::empty());
    assert_eq!(call(&mut off, "remotefiles_connections", "{}").unwrap(), "No connection is saved.");
    let e = call(&mut off, "remotefiles_connect", r#"{"name":"nas"}"#).unwrap_err();
    assert!(e.contains("no saved connection"), "{e}");
    assert!(call(&mut a, "remotefiles_nothing", "{}").unwrap_err().contains("no tool"));
}
