use super::*;

#[test]
fn test_elasticsearch_res_values() {
    assert_eq!(ELASTICSEARCH.item, Item::Elasticsearch);
    assert_eq!(ELASTICSEARCH.ns, NAMESPACE);
    assert_eq!(ELASTICSEARCH.pod, "elasticsearch");
    assert_eq!(ELASTICSEARCH.cpu_req, "250m");
    assert_eq!(ELASTICSEARCH.cpu_lim, "2");
    assert_eq!(ELASTICSEARCH.mem_req, "1Gi");
    assert_eq!(ELASTICSEARCH.mem_lim, "1536Mi");
    assert_eq!(ELASTICSEARCH.idle_mb, 925);
}

#[test]
fn test_opensearch_res_values() {
    assert_eq!(OPENSEARCH.item, Item::OpenSearch);
    assert_eq!(OPENSEARCH.ns, NAMESPACE);
    assert_eq!(OPENSEARCH.pod, "opensearch");
    assert_eq!(OPENSEARCH.cpu_req, "100m");
    assert_eq!(OPENSEARCH.cpu_lim, "2");
    assert_eq!(OPENSEARCH.mem_req, "1Gi");
    assert_eq!(OPENSEARCH.mem_lim, "1536Mi");
    assert_eq!(OPENSEARCH.idle_mb, 990);
}

#[test]
fn test_clickhouse_res_values() {
    assert_eq!(CLICKHOUSE.item, Item::ClickHouse);
    assert_eq!(CLICKHOUSE.ns, NAMESPACE);
    assert_eq!(CLICKHOUSE.pod, "clickhouse");
    assert_eq!(CLICKHOUSE.cpu_req, "100m");
    assert_eq!(CLICKHOUSE.cpu_lim, "1");
    assert_eq!(CLICKHOUSE.mem_req, "512Mi");
    assert_eq!(CLICKHOUSE.mem_lim, "1Gi");
    assert_eq!(CLICKHOUSE.idle_mb, 775);
}

#[test]
fn test_graphdb_res_values() {
    assert_eq!(GRAPHDB.item, Item::GraphDb);
    assert_eq!(GRAPHDB.ns, NAMESPACE);
    assert_eq!(GRAPHDB.pod, "graphdb");
    assert_eq!(GRAPHDB.cpu_req, "100m");
    assert_eq!(GRAPHDB.cpu_lim, "2");
    assert_eq!(GRAPHDB.mem_req, "640Mi");
    assert_eq!(GRAPHDB.mem_lim, "1Gi");
    assert_eq!(GRAPHDB.idle_mb, 400);
}

#[test]
fn test_prometheus_res_values() {
    assert_eq!(PROMETHEUS.item, Item::Prometheus);
    assert_eq!(PROMETHEUS.ns, PROM_NAMESPACE);
    assert_eq!(PROMETHEUS.pod, "prometheus");
    assert_eq!(PROMETHEUS.cpu_req, "100m");
    assert_eq!(PROMETHEUS.cpu_lim, "500m");
    assert_eq!(PROMETHEUS.mem_req, "256Mi");
    assert_eq!(PROMETHEUS.mem_lim, "768Mi");
    assert_eq!(PROMETHEUS.idle_mb, 190);
}

#[test]
fn test_gitea_res_values() {
    assert_eq!(GITEA.item, Item::Gitea);
    assert_eq!(GITEA.ns, gitea::NAMESPACE);
    assert_eq!(GITEA.pod, "gitea");
    assert_eq!(GITEA.cpu_req, "100m");
    assert_eq!(GITEA.cpu_lim, "1");
    assert_eq!(GITEA.mem_req, "256Mi");
    assert_eq!(GITEA.mem_lim, "1Gi");
    assert_eq!(GITEA.idle_mb, 180);
}

#[test]
fn test_matrix_res_values() {
    assert_eq!(MATRIX.item, Item::Matrix);
    assert_eq!(MATRIX.ns, matrix::NS);
    assert_eq!(MATRIX.pod, "matrix");
    assert_eq!(MATRIX.cpu_req, "50m");
    assert_eq!(MATRIX.cpu_lim, "1");
    assert_eq!(MATRIX.mem_req, "128Mi");
    assert_eq!(MATRIX.mem_lim, "512Mi");
    assert_eq!(MATRIX.idle_mb, 0);
}

#[test]
fn test_seaweedfs_res_values() {
    assert_eq!(SEAWEEDFS.item, Item::SeaweedFs);
    assert_eq!(SEAWEEDFS.ns, objstore::NS);
    assert_eq!(SEAWEEDFS.pod, "seaweedfs");
    assert_eq!(SEAWEEDFS.cpu_req, "100m");
    assert_eq!(SEAWEEDFS.cpu_lim, "1");
    assert_eq!(SEAWEEDFS.mem_req, "256Mi");
    assert_eq!(SEAWEEDFS.mem_lim, "1Gi");
    assert_eq!(SEAWEEDFS.idle_mb, 0);
}

#[test]
fn test_rustfs_res_values() {
    assert_eq!(RUSTFS.item, Item::RustFs);
    assert_eq!(RUSTFS.ns, objstore::NS);
    assert_eq!(RUSTFS.pod, "rustfs");
    assert_eq!(RUSTFS.cpu_req, "100m");
    assert_eq!(RUSTFS.cpu_lim, "1");
    assert_eq!(RUSTFS.mem_req, "256Mi");
    assert_eq!(RUSTFS.mem_lim, "1Gi");
    assert_eq!(RUSTFS.idle_mb, 0);
}

#[test]
fn test_registry_res_values() {
    assert_eq!(REGISTRY.item, Item::Registry);
    assert_eq!(REGISTRY.ns, crate::regsetup::IN_NS);
    assert_eq!(REGISTRY.pod, crate::regsetup::IN_NAME);
    assert_eq!(REGISTRY.cpu_req, "50m");
    assert_eq!(REGISTRY.cpu_lim, "500m");
    assert_eq!(REGISTRY.mem_req, "64Mi");
    assert_eq!(REGISTRY.mem_lim, "512Mi");
    assert_eq!(REGISTRY.idle_mb, 0);
}

#[test]
fn test_lemonade_res_values() {
    assert_eq!(LEMONADE.item, Item::Lemonade);
    assert_eq!(LEMONADE.ns, LEMONADE_NAMESPACE);
    assert_eq!(LEMONADE.pod, "lemonade");
    assert_eq!(LEMONADE.cpu_req, "500m");
    assert_eq!(LEMONADE.cpu_lim, "6");
    assert_eq!(LEMONADE.mem_req, "1Gi");
    assert_eq!(LEMONADE.mem_lim, "16Gi");
    assert_eq!(LEMONADE.idle_mb, 0);
}

#[test]
fn test_ollama_res_values() {
    assert_eq!(OLLAMA.item, Item::Ollama);
    assert_eq!(OLLAMA.ns, LEMONADE_NAMESPACE);
    assert_eq!(OLLAMA.pod, "ollama");
    assert_eq!(OLLAMA.cpu_req, "500m");
    assert_eq!(OLLAMA.cpu_lim, "6");
    assert_eq!(OLLAMA.mem_req, "2Gi");
    assert_eq!(OLLAMA.mem_lim, "16Gi");
    assert_eq!(OLLAMA.idle_mb, 0);
}

#[test]
fn test_mem_mb_mi_suffix() {
    assert_eq!(mem_mb("512Mi"), 512);
    assert_eq!(mem_mb("1024Mi"), 1024);
}

#[test]
fn test_mem_mb_gi_suffix() {
    assert_eq!(mem_mb("1Gi"), 1024);
    assert_eq!(mem_mb("2Gi"), 2048);
    assert_eq!(mem_mb("0Gi"), 0);
}

#[test]
fn test_mem_mb_invalid_suffix() {
    assert_eq!(mem_mb("512"), 0);
    assert_eq!(mem_mb("1000"), 0);
    assert_eq!(mem_mb("abc"), 0);
}
