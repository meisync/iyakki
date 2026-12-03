//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo catalog; and the same for the Installed and Settings pages.
use iyakki_app_store::{Section, StoreApp};
use iyakki_ui_sdk::store::MemStore;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| StoreApp::new(Box::new(MemStore::demo()))) > 0);
}

#[test]
fn every_control_of_the_installed_and_settings_pages_answers_a_finger() {
    for s in [Section::Installed, Section::Publishers, Section::Settings] {
        assert!(
            iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
                let mut a = StoreApp::new(Box::new(MemStore::demo()));
                a.show_section(s);
                a
            }) > 0
        );
    }
}

#[test]
fn every_control_of_the_drivers_and_groups_pages_answers_a_finger() {
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = StoreApp::new(Box::new(MemStore::demo().with_drivers()));
            a.show_section(Section::Installed);
            a.run_tool("storeapp_filter", r#"{"what":"type","value":"Drivers"}"#).unwrap();
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let m = MemStore::demo();
            let mut a = StoreApp::new(Box::new(m));
            a.run_tool("storeapp_group", r#"{"action":"make","name":"Work"}"#).unwrap();
            a.run_tool("storeapp_view", r#"{"view":"groups"}"#).unwrap();
            a.show_section(Section::Installed);
            a
        }) > 0
    );
}

#[test]
fn every_control_of_the_setup_pages_answers_a_finger() {
    use iyakki_app_store::SetupTab;
    use iyakki_ui_sdk::setup::MemSetup;
    for t in SetupTab::ALL {
        assert!(
            iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
                let mut a = StoreApp::new(Box::new(MemStore::demo().with_setup(MemSetup::demo(true))));
                a.show_setup_tab(t);
                a
            }) > 0
        );
    }
    // the plan page
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = StoreApp::new(Box::new(MemStore::demo().with_setup(MemSetup::demo(true))));
            a.show_setup_tab(SetupTab::Software);
            a.setup_press("ollama");
            a
        }) > 0
    );
    // the removal review
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let s = MemSetup::demo(true);
            let mut a = StoreApp::new(Box::new(MemStore::demo().with_setup(s)));
            a.show_setup_tab(SetupTab::Software);
            a.setup_plan_remove("python");
            a
        }) > 0
    );
}

/// The Setup search field (F-SDK-7441) narrowed to some cards, and narrowed to none: every control of the page answers a finger in both states.
#[test]
fn every_control_of_the_setup_page_while_the_search_narrows_it_answers_a_finger() {
    use iyakki_app_store::{SetupFilter, SetupTab};
    use iyakki_ui_sdk::setup::MemSetup;
    for query in ["ollama", "no such card"] {
        assert!(
            iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
                let mut a = StoreApp::new(Box::new(MemStore::demo().with_setup(MemSetup::demo(true))));
                a.show_setup_tab(SetupTab::Software);
                a.setup_narrow(query, SetupFilter::All, "").unwrap();
                a
            }) > 0
        );
    }
}
