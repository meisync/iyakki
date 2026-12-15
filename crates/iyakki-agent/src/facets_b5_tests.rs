//! The setup lookup of the Dev cluster page answered by the core with its own transport and folder (KI-3960).

use std::sync::Arc;

use iyakki_agent_api::ServicesFacetB5;
use iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_shared::k3sdev::{Backend, Instance};

use crate::services::Services;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn b5(tag: &str) -> Arc<dyn ServicesFacetB5> {
    let d = crate::testdir::outside_project("facets-b5", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap().b5()
}

#[test]
fn the_lookup_here_says_why_when_the_core_has_no_transport() {
    let b = b5("nonet");
    let e = b.k3s_lookup_here(Backend::Native, "none", None).unwrap_err();
    assert!(e.contains("no network connection"), "{e}");
}

#[test]
fn a_cluster_folder_named_from_outside_must_be_one_of_the_cluster_family_of_the_data_folder() {
    let b = b5("folders");
    for bad in ["../etc", "k3s-dev/../../etc", "elsewhere", "/etc", "k3s-dev\\x"] {
        let mut i = Instance::extra("lab", 1);
        i.dir_name = bad.into();
        let e = b.k3s_lookup_here(Backend::Native, "none", Some(&i)).unwrap_err();
        assert!(e.contains("not one of this machine's"), "{bad}: {e}");
    }
    // a good one gets past the folder rule (and then meets the missing transport)
    let ok = Instance::extra("lab", 1);
    assert!(b.k3s_lookup_here(Backend::Native, "none", Some(&ok)).unwrap_err().contains("no network connection"));
}
