//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo repositories.
use iyakki_app_git::GitApp;
use iyakki_ui_sdk::git::MemGit;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| GitApp::new(Box::new(MemGit::demo()))) > 0);
}

#[test]
fn every_control_of_the_hosts_the_repositories_the_branches_and_the_actions_answers_a_finger() {
    let hosts = || {
        let m = MemGit::demo();
        m.demo_hosts();
        m
    };
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.open_hosts();
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.open_hosts();
            a.open_host("gh");
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.open_hosts();
            a.open_host("gh");
            a.open_repo("team/website");
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.open_hosts();
            a.open_host("gh");
            a.open_repo("team/website");
            a.choose_repo_tab(iyakki_app_git::RepoTab::Issues);
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.run_tool("git_branches", "{\"repo\":\"website\"}").unwrap();
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.run_tool("git_parts", "{\"repo\":\"website\",\"path\":\"src/main.rs\"}").unwrap();
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = GitApp::new(Box::new(hosts()));
            a.run_tool("git_branches", "{\"repo\":\"website\"}").unwrap();
            a.open_more();
            a
        }) > 0
    );
}
