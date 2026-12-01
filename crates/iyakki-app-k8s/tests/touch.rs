//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo cluster.
use iyakki_app_k8s::K8sApp;
use iyakki_ui_sdk::k8s::MemK8s;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| K8sApp::new(Box::new(MemK8s::demo()))) > 0);
}

#[test]
fn every_control_of_the_forwards_page_the_related_tab_and_a_secret_answers_a_finger() {
    use iyakki_ui_sdk::k8s::{ObjKey, Tab};
    let seeded = || {
        let m = MemK8s::demo();
        m.add_forward("default", "svc/web", 80, 40001);
        m
    };
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = K8sApp::new(Box::new(seeded()));
            a.open_forwards();
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = K8sApp::new(Box::new(seeded()));
            a.open(ObjKey { kind: "pods".into(), ns: "default".into(), name: "web-6d8f9c7b5-abcde".into() });
            a.choose_tab(Tab::Related);
            a
        }) > 0
    );
    assert!(
        iyakki_ui_sdk::touchcheck::assert_touchable(&|| {
            let mut a = K8sApp::new(Box::new(seeded()));
            a.open(ObjKey { kind: "secrets".into(), ns: "data".into(), name: "db-password".into() });
            a
        }) > 0
    );
}
