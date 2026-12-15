//! This computer's own developer namespace for fleet jobs (F-FLEET-42), written first: a missing `dev-<computer>` is made by the core only after the person's
//! yes (the question first, nothing made without it), a namespace the core or the dev flow made is used as it is, one it did not make is never taken over,
//! a computer name that cannot make a namespace is said in words, no cluster is said in words, and the objects are the core's own (the same guard rails as
//! the developer flow: quota, limits, service account).
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code
#[cfg(test)]
use super::*;
use crate::devmode::kubedev::{KubeErr, KubeRunner};
use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Cluster {
    pub(crate) installed: bool,
    pub(crate) ns: Mutex<Option<Value>>,
    pub(crate) applied: Mutex<Vec<Vec<Value>>>,
}

impl KubeRunner for Cluster {
    fn installed(&self) -> bool {
        self.installed
    }
    fn namespace(&self, _ns: &str) -> Result<Option<Value>, KubeErr> {
        Ok(self.ns.lock().unwrap().clone())
    }
    fn apply_core(&self, objects: &[Value]) -> Result<(), KubeErr> {
        self.applied.lock().unwrap().push(objects.to_vec());
        *self.ns.lock().unwrap() = objects.iter().find(|o| o["kind"] == "Namespace").cloned();
        Ok(())
    }
    fn delete_namespace(&self, _ns: &str) -> Result<(), KubeErr> {
        panic!("the fleet never deletes a namespace")
    }
    fn apply(&self, _ns: &str, _o: &[Value], _c: bool) -> Result<Vec<String>, KubeErr> {
        panic!("not here")
    }
    fn delete(&self, _ns: &str, _k: &str, _n: &str) -> Result<String, KubeErr> {
        panic!("not here")
    }
    fn get(&self, _ns: &str, _k: &str, _n: Option<&str>) -> Result<Value, KubeErr> {
        panic!("not here")
    }
    fn logs(&self, _ns: &str, _t: &str, _c: Option<&str>, _tail: u32) -> Result<String, KubeErr> {
        panic!("not here")
    }
    fn wait(&self, _ns: &str, _k: &str, _n: &str, _c: &str, _t: u32) -> Result<String, KubeErr> {
        panic!("not here")
    }
    fn pvc_dir(&self, _ns: &str, _p: &str) -> Result<std::path::PathBuf, KubeErr> {
        Err(KubeErr::Other("none".into()))
    }
    fn pvc_dir_ro(&self, _ns: &str, _p: &str) -> Result<std::path::PathBuf, KubeErr> {
        Err(KubeErr::Other("none".into()))
    }
}

pub(crate) fn cluster() -> Cluster {
    Cluster { installed: true, ..Default::default() }
}

#[test]
fn a_missing_namespace_is_made_only_after_the_yes_and_by_the_core_with_the_guard_rails() {
    let c = cluster();
    assert_eq!(state(&c, "lenovo").unwrap(), NsState::Missing("dev-lenovo".into()));
    let (done, text) = ensure(&c, "lenovo", false).unwrap();
    assert!(!done && text.contains("dev-lenovo") && text.contains('?'), "{text}");
    assert!(c.applied.lock().unwrap().is_empty(), "a question makes nothing");
    let (done, text) = ensure(&c, "lenovo", true).unwrap();
    assert!(done && text.contains("dev-lenovo"), "{text}");
    let applied = c.applied.lock().unwrap();
    assert_eq!(applied.len(), 1);
    let kinds: Vec<&str> = applied[0].iter().filter_map(|o| o["kind"].as_str()).collect();
    for k in ["Namespace", "ResourceQuota", "LimitRange", "ServiceAccount"] {
        assert!(kinds.contains(&k), "{kinds:?}");
    }
    drop(applied);
    assert_eq!(state(&c, "lenovo").unwrap(), NsState::Ready("dev-lenovo".into()));
    let (done, text) = ensure(&c, "lenovo", true).unwrap();
    assert!(done && text.contains("already"), "a second yes changes nothing: {text}");
    assert_eq!(c.applied.lock().unwrap().len(), 1);
}

#[test]
fn a_namespace_the_developer_flow_made_is_used_and_one_the_core_did_not_make_is_never_taken_over() {
    let made = cluster();
    *made.ns.lock().unwrap() = Some(json!({"kind": "Namespace", "metadata": {"name": "dev-lenovo", "labels": {"iyakki.dev/managed": "true", "iyakki.dev/computer": "lenovo", "iyakki.dev/key": "abcd"}}}));
    assert_eq!(state(&made, "lenovo").unwrap(), NsState::Ready("dev-lenovo".into()));
    let other = cluster();
    *other.ns.lock().unwrap() = Some(json!({"kind": "Namespace", "metadata": {"name": "dev-lenovo", "labels": {"team": "x"}}}));
    assert_eq!(state(&other, "lenovo").unwrap(), NsState::Foreign("dev-lenovo".into()));
    let e = ensure(&other, "lenovo", true).unwrap_err();
    assert!(e.contains("not made by IYAKKI") && e.contains("dev-lenovo"), "{e}");
    assert!(other.applied.lock().unwrap().is_empty(), "nothing was changed in a namespace that is not ours");
}

#[test]
fn no_cluster_and_a_computer_name_that_cannot_make_a_namespace_are_said_in_words() {
    let none = Cluster::default();
    assert_eq!(state(&none, "lenovo").unwrap(), NsState::NoCluster);
    assert!(ensure(&none, "lenovo", true).unwrap_err().contains("no dev cluster"));
    let c = cluster();
    for bad in ["Lenovo", "-x", "x-", "", "has space"] {
        let e = state(&c, bad).unwrap_err();
        assert!(e.contains("cannot make a namespace"), "{bad:?}: {e}");
    }
    assert!(c.applied.lock().unwrap().is_empty());
}
