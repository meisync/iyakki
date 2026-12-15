//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo cluster.
use iyakki_app_mesh::MeshApp;
use iyakki_ui_sdk::mesh::MemMesh;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| MeshApp::new(Box::new(MemMesh::new("http://consul.local:8500")))) > 0);
}
