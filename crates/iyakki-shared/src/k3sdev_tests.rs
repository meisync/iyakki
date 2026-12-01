use super::*;

const ROUTE_HEADER: &str = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT";

#[test]
fn default_route_up_on_ethernet_is_found() {
    let text = format!("{ROUTE_HEADER}\neth0\t00000000\t0102A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0");
    assert!(has_default_route(&text));
}

#[test]
fn default_route_on_loopback_does_not_count() {
    let text = format!("{ROUTE_HEADER}\nlo\t00000000\t00000000\t0001\t0\t0\t0\t00000000\t0\t0\t0");
    assert!(!has_default_route(&text));
}

#[test]
fn default_route_not_up_does_not_count() {
    let text = format!("{ROUTE_HEADER}\neth0\t00000000\t0102A8C0\t0002\t0\t0\t100\t00000000\t0\t0\t0");
    assert!(!has_default_route(&text));
}

#[test]
fn route_with_non_zero_destination_or_mask_does_not_count() {
    let dest = format!("{ROUTE_HEADER}\neth0\t0A000000\t0102A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0");
    assert!(!has_default_route(&dest));
    let mask = format!("{ROUTE_HEADER}\neth0\t00000000\t0102A8C0\t0003\t0\t0\t100\tFF000000\t0\t0\t0");
    assert!(!has_default_route(&mask));
}

#[test]
fn malformed_and_empty_route_text_has_no_default() {
    assert!(!has_default_route(""));
    assert!(!has_default_route(ROUTE_HEADER));
    assert!(!has_default_route(&format!("{ROUTE_HEADER}\neth0 00000000")));
}

#[test]
fn primary_instance_uses_the_historic_names_and_ports() {
    let p = Instance::primary();
    assert_eq!(p.id, "local");
    assert_eq!(p.dir_name, "k3s-dev");
    assert_eq!(p.api_port, 6443);
    assert_eq!(p.kubelet_port, 10250);
    assert_eq!(p.node_name, "iyakki-dev");
    assert_eq!(p.pod_name, "iyakki-k3s");
    assert_eq!(p.cluster_cidr, "10.42.0.0/16");
    assert_eq!(p.service_cidr, "10.43.0.0/16");
    assert!(p.primary);
}

#[test]
fn primary_instance_dns_and_ports() {
    let p = Instance::primary();
    assert_eq!(p.cluster_dns(), "10.43.0.10");
    assert_eq!(p.extra_ports(), vec![10250]);
    assert_eq!(p.all_ports(), vec![6443, 10250]);
}

#[test]
fn extra_instance_slot_one_derives_its_names_and_ranges() {
    let e = Instance::extra("b", 1);
    assert!(!e.primary);
    assert_eq!(e.dir_name, "k3s-dev-b");
    assert_eq!(e.api_port, 6543);
    assert_eq!(e.kubelet_port, 10260);
    assert_eq!(e.node_name, "iyakki-dev-b");
    assert_eq!(e.pod_name, "iyakki-k3s-b");
    assert_eq!(e.cluster_cidr, "10.44.0.0/16");
    assert_eq!(e.service_cidr, "10.45.0.0/16");
    assert_eq!(e.cluster_dns(), "10.45.0.10");
    assert_eq!(e.extra_ports(), vec![10260, 10261, 10262, 10263, 10264]);
    assert_eq!(e.all_ports(), vec![6543, 10260, 10261, 10262, 10263, 10264]);
}

#[test]
fn extra_instance_slot_is_clamped_to_1_and_60() {
    assert_eq!(Instance::extra("c", 0).api_port, 6543);
    let high = Instance::extra("d", 200);
    assert_eq!(high.api_port, 12443);
    assert_eq!(high.kubelet_port, 10850);
    assert_eq!(high.cluster_cidr, "10.162.0.0/16");
    assert_eq!(high.service_cidr, "10.163.0.0/16");
}

#[test]
fn primary_instance_has_no_extra_flags() {
    assert!(instance_flags(&Instance::primary()).is_empty());
}

#[test]
fn extra_instance_flags_keep_it_off_the_primary_ports() {
    let flags = instance_flags(&Instance::extra("b", 1));
    assert_eq!(flags.len(), 9);
    assert_eq!(flags[0], "--https-listen-port=6543");
    assert_eq!(flags[1], "--cluster-cidr=10.44.0.0/16");
    assert_eq!(flags[2], "--service-cidr=10.45.0.0/16");
    assert_eq!(flags[3], "--cluster-dns=10.45.0.10");
    assert_eq!(flags[4], "--kubelet-arg=port=10260");
    assert_eq!(flags[5], "--kubelet-arg=healthz-port=10261");
    assert_eq!(flags[6], "--kube-proxy-arg=metrics-bind-address=127.0.0.1:10262");
    assert_eq!(flags[7], "--kube-controller-manager-arg=secure-port=10263");
    assert_eq!(flags[8], "--kube-scheduler-arg=secure-port=10264");
}

#[test]
fn server_args_for_primary_name_the_node_and_disable_extras() {
    let l = Layout::new(std::path::Path::new("/var/lib/iyakki"));
    let v = server_args(&l);
    assert_eq!(v[0], "server");
    let pos = v.iter().position(|a| a == "--node-name").expect("node name flag");
    assert_eq!(v[pos + 1], "iyakki-dev");
    assert!(v.windows(2).any(|w| w[0] == "--disable" && w[1] == "traefik"));
    assert!(v.windows(2).any(|w| w[0] == "--disable" && w[1] == "servicelb"));
    assert!(!v.iter().any(|a| a.starts_with("--https-listen-port")));
}

#[test]
fn server_args_for_extra_include_its_flags() {
    let l = Layout::new(std::path::Path::new("/var/lib/iyakki"));
    let v = server_args_for(&l, &Instance::extra("b", 1));
    assert!(v.contains(&"--https-listen-port=6543".to_string()));
    let pos = v.iter().position(|a| a == "--node-name").expect("node name flag");
    assert_eq!(v[pos + 1], "iyakki-dev-b");
}

#[test]
fn image_tag_replaces_plus_with_dash() {
    assert_eq!(image_for("v1.31.1+k3s1"), "docker.io/rancher/k3s:v1.31.1-k3s1");
}

#[test]
fn human_sizes_in_gb_and_mb() {
    assert_eq!(human(0), "0 MB");
    assert_eq!(human(5 << 20), "5 MB");
    assert_eq!(human(1 << 30), "1.0 GB");
    assert_eq!(human(3 << 29), "1.5 GB");
}

#[test]
fn ports_for_primary_lists_api_kubelet_and_common() {
    let v = ports_for(&Instance::primary());
    assert_eq!(v.len(), 4);
    assert_eq!(v[0], ("6443/tcp".to_string(), "the Kubernetes API (kubectl)"));
    assert_eq!(v[1], ("10250/tcp".to_string(), "the kubelet"));
    assert_eq!(v[2].0, "8472/udp");
    assert_eq!(v[3].0, "30000-32767/tcp");
}

#[test]
fn ports_for_extra_adds_the_health_range() {
    let v = ports_for(&Instance::extra("b", 1));
    assert_eq!(v.len(), 5);
    assert_eq!(v[0].0, "6543/tcp");
    assert_eq!(v[1].0, "10260/tcp");
    assert_eq!(v[2].0, "10261-10264/tcp");
}

#[test]
fn ports_is_ports_for_primary() {
    assert_eq!(ports(), ports_for(&Instance::primary()));
    assert_eq!(ports_common().len(), 2);
}

#[test]
fn constants_have_documented_values() {
    assert_eq!(API_PORT, 6443);
    assert_eq!(MAX_FAILURES, 5);
    assert_eq!(FAIL_WINDOW, Duration::from_secs(600));
    assert_eq!(DISK_ALERT_PCT, 85);
    assert_eq!(NODE_IP, "10.255.77.1");
}
