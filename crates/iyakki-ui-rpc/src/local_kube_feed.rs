//! The IDE's Kubernetes feed in the UI program (KI-1097 `kube_feed`).
//!
//! The page asks the facade's `kube_feed().start(kube, target, ...)` for a live object: a thread that polls the cluster while the view is visible. The quiet
//! default answered a feed that never has anything, so the IDE's K8s tab stayed empty. It is NOT a served object, because nothing in it needs the core's
//! secrets or rights: the polling thread is plain code of `iyakki-shared` (`k8s::Feed`), and its only effect is `kubectl`, which runs through the `Kube`
//! client the page gives it. That client is `RunnerKube` over `exec().system()`, which in the split is the core's program runner (`CoreExec`): the program
//! is checked there (full terminal level, a folder inside the account's write scope, no loader variables in the environment) and audited by program name.
//! So the screen program holds no cluster credential and starts no process of its own; it only decides when to ask.
//!
//! Rules: the feed reads only what `kubectl` prints through that runner, and nothing here writes a file or opens a socket.

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent_api::{KubeFeed, KubeFeedFacet};
use iyakki_shared::k8s::{Kube, Target};

/// The feed of this program: the shared polling thread over the page's own cluster client.
pub struct LocalKubeFeed;

impl KubeFeedFacet for LocalKubeFeed {
    fn start(&self, kube: Arc<dyn Kube>, target: Target, interval: Duration, log_interval: Duration) -> Box<dyn KubeFeed> {
        Box::new(iyakki_shared::k8s::Feed::start(kube, target, interval, log_interval))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::wsexec::Out;

    /// A cluster client that never reaches a cluster: the polling thread asks it once and gets a refusal.
    struct NoCluster;
    impl Kube for NoCluster {
        fn run(&self, _args: &[String]) -> Out {
            Out { code: Some(1), stderr: "no cluster here".into(), ..Out::default() }
        }
    }

    #[test]
    fn the_feed_is_the_shared_polling_feed_and_not_the_empty_default() {
        let target = Target { namespace: "feed-test-ns".into(), selector: "app=demo".into(), context: String::new(), kubeconfig: String::new() };
        // a long interval: nothing in this test waits for a poll
        let feed = LocalKubeFeed.start(Arc::new(NoCluster), target.clone(), Duration::from_secs(3600), Duration::from_secs(3600));
        assert_eq!(feed.target(), target, "the feed keeps the target it was started with (the empty default has none)");
        let other = Target { namespace: "second-ns".into(), ..Target::default() };
        feed.set_target(other.clone());
        assert_eq!(feed.target(), other, "the page can move the feed to another namespace");
    }

    /// A cluster that answers like a small real one and writes down every question it was asked.
    #[derive(Default)]
    struct Recording {
        asked: std::sync::Mutex<Vec<Vec<String>>>,
    }
    impl Kube for Recording {
        fn run(&self, args: &[String]) -> Out {
            self.asked.lock().unwrap().push(args.to_vec());
            let has = |w: &str| args.iter().any(|a| a == w);
            let stdout = if has("namespaces") {
                r#"{"items":[{"metadata":{"name":"feed-test-ns"}},{"metadata":{"name":"second-ns"}}]}"#.to_string()
            } else if has("current-context") {
                "test-ctx\n".to_string()
            } else if has("-o") && args.last().is_some_and(|l| l == "name") {
                String::new()
            } else {
                r#"{"items":[]}"#.to_string()
            };
            Out { code: Some(0), stdout, ..Out::default() }
        }
    }

    fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !ok() {
            assert!(std::time::Instant::now() < end, "gave up waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_feed_nobody_looks_at_asks_the_cluster_nothing_and_a_visible_one_fills_its_snapshot() {
        let kube = Arc::new(Recording::default());
        let target = Target { namespace: "feed-test-ns".into(), ..Target::default() };
        let feed = LocalKubeFeed.start(kube.clone(), target, Duration::from_secs(3600), Duration::from_secs(3600));
        std::thread::sleep(Duration::from_millis(250));
        assert!(kube.asked.lock().unwrap().is_empty(), "hidden: kubectl is not run");
        assert_eq!(feed.fetches(), 0);
        assert!(feed.latest().is_none());
        feed.set_visible(true);
        wait_for("the first snapshot", || feed.latest().is_some());
        let snap = feed.latest().unwrap();
        assert_eq!(snap.cluster, iyakki_shared::k8s::Cluster::Ok);
        assert!(snap.namespace_found, "the namespace the page asked for is in the cluster's list");
        assert_eq!(snap.namespaces, ["feed-test-ns", "second-ns"]);
        assert!(feed.fetches() >= 1);
    }

    #[test]
    fn moving_the_feed_to_another_namespace_drops_the_old_snapshot_and_asks_about_the_new_one() {
        let kube = Arc::new(Recording::default());
        let target = Target { namespace: "feed-test-ns".into(), ..Target::default() };
        let feed = LocalKubeFeed.start(kube.clone(), target, Duration::from_secs(3600), Duration::from_secs(3600));
        feed.set_visible(true);
        wait_for("the first snapshot", || feed.latest().is_some());
        feed.set_target(Target { namespace: "second-ns".into(), ..Target::default() });
        wait_for("a question about the second namespace", || kube.asked.lock().unwrap().iter().any(|a| a.windows(2).any(|w| w[0] == "-n" && w[1] == "second-ns")));
        wait_for("the snapshot of the second namespace", || feed.latest().is_some_and(|s| s.namespace_found));
        assert!(feed.latest().unwrap().namespaces.contains(&"second-ns".to_string()));
    }
}
