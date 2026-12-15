use super::*;

#[test]
fn image_step_existing_eq() {
    assert_eq!(ImageStep::Existing, ImageStep::Existing);
}

#[test]
fn image_step_push_eq() {
    assert_eq!(
        ImageStep::Push {
            dest: "registry.example.com/repo:tag".to_string()
        },
        ImageStep::Push {
            dest: "registry.example.com/repo:tag".to_string()
        }
    );
}

#[test]
fn image_step_tar_eq() {
    assert_eq!(
        ImageStep::Tar {
            path: "/home/pat/image.tar".to_string()
        },
        ImageStep::Tar {
            path: "/home/pat/image.tar".to_string()
        }
    );
}

#[test]
fn image_step_push_ne() {
    assert_ne!(
        ImageStep::Push {
            dest: "registry.example.com/repo:tag".to_string()
        },
        ImageStep::Push {
            dest: "registry.example.com/repo:tag2".to_string()
        }
    );
}

#[test]
fn vault_plan_none_eq() {
    assert_eq!(VaultPlan::None, VaultPlan::None);
}

#[test]
fn vault_plan_remote_eq() {
    assert_eq!(
        VaultPlan::Remote("https://vault.example.com".to_string()),
        VaultPlan::Remote("https://vault.example.com".to_string())
    );
}

#[test]
fn vault_plan_own_eq() {
    assert_eq!(VaultPlan::Own, VaultPlan::Own);
}

#[test]
fn cluster_ref_eq() {
    let ref1 = ClusterRef {
        name: "local k3s".to_string(),
        looks_like_production: true,
        read_only: Some("maintenance".to_string()),
        changes_allowed: false,
    };
    let ref2 = ClusterRef {
        name: "local k3s".to_string(),
        looks_like_production: true,
        read_only: Some("maintenance".to_string()),
        changes_allowed: false,
    };
    assert_eq!(ref1, ref2);
}

#[test]
fn plan_default() {
    let plan = Plan::default();
    assert_eq!(plan.documents, Vec::<(String, String)>::new());
    assert_eq!(plan.notes, Vec::<String>::new());
    assert_eq!(plan.blockers, Vec::<String>::new());
    assert_eq!(plan.image, None);
}

#[test]
fn plan_eq() {
    let plan1 = Plan {
        documents: vec![("file1.yaml".to_string(), "content1".to_string())],
        notes: vec!["note1".to_string()],
        blockers: vec!["blocker1".to_string()],
        image: Some(ImageStep::Existing),
    };
    let plan2 = Plan {
        documents: vec![("file1.yaml".to_string(), "content1".to_string())],
        notes: vec!["note1".to_string()],
        blockers: vec!["blocker1".to_string()],
        image: Some(ImageStep::Existing),
    };
    assert_eq!(plan1, plan2);
}

#[test]
fn launch_spec_clone() {
    let spec = LaunchSpec {
        tenant: "test-tenant".to_string(),
        image: "custom-image".to_string(),
        vault: VaultPlan::Remote("https://vault.example.com".to_string()),
        routes: crate::cloudroute::RouteTable::default(),
        step: ImageStep::Push {
            dest: "registry.example.com/repo:tag".to_string(),
        },
        cluster: ClusterRef {
            name: "local k3s".to_string(),
            looks_like_production: true,
            read_only: Some("maintenance".to_string()),
            changes_allowed: false,
        },
    };
    let cloned = spec.clone();
    assert_eq!(spec.tenant, cloned.tenant);
    assert_eq!(spec.image, cloned.image);
    assert_eq!(spec.vault, cloned.vault);
    assert_eq!(spec.step, cloned.step);
    assert_eq!(spec.cluster, cloned.cluster);
}

#[test]
fn image_step_push_dest() {
    let step = ImageStep::Push {
        dest: "192.0.2.1:5000/myrepo:latest".to_string(),
    };
    if let ImageStep::Push { dest } = step {
        assert_eq!(dest, "192.0.2.1:5000/myrepo:latest");
    } else {
        panic!("Expected Push variant");
    }
}

#[test]
fn image_step_tar_path() {
    let step = ImageStep::Tar {
        path: "/home/pat/image.tar".to_string(),
    };
    if let ImageStep::Tar { path } = step {
        assert_eq!(path, "/home/pat/image.tar");
    } else {
        panic!("Expected Tar variant");
    }
}
