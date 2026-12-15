"""F-QA-21: the stub Kubernetes API server answers real REST reads, the error modes, refuses writes, and a real `kubectl` can read it (skipped when none is installed)."""
import json
import os
import shutil
import subprocess
import sys
import unittest
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import cluster  # noqa: E402
import netfakes  # noqa: E402


def get(url, method="GET"):
    try:
        with urllib.request.urlopen(urllib.request.Request(url, method=method), timeout=10) as r:
            return r.status, json.loads(r.read() or b"{}")
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"{}")


class Stub(unittest.TestCase):
    def test_the_profile_asks_for_the_ram_and_cpus_a_real_k3s_needs_and_the_stub_is_a_net_fake(self):
        self.assertGreaterEqual(cluster.PROFILE["mem_mb"], 6144)
        self.assertGreaterEqual(cluster.PROFILE["smp"], 4)
        self.assertIs(netfakes.FAKES["kubeapi"], cluster.StubKubeApi)
        self.assertIn("kubeapi", netfakes.GUEST_PORT)

    def test_version_namespaces_pods_and_one_pod(self):
        with cluster.StubKubeApi() as k:
            self.assertEqual(get(k.url("/version"))[1]["gitVersion"], "v1.31.4+k3s1")
            self.assertEqual([i["metadata"]["name"] for i in get(k.url("/api/v1/namespaces"))[1]["items"]], ["default", "kube-system"])
            names = sorted(i["metadata"]["name"] for i in get(k.url("/api/v1/pods"))[1]["items"])
            self.assertEqual(names, ["broken-0", "coredns-0", "hello-0"])
            self.assertEqual([i["metadata"]["name"] for i in get(k.url("/api/v1/namespaces/default/pods"))[1]["items"]], ["hello-0", "broken-0"])
            self.assertEqual(get(k.url("/api/v1/namespaces/default/pods/hello-0"))[1]["status"]["phase"], "Running")
            st, body = get(k.url("/api/v1/namespaces/default/pods/nope"))
            self.assertEqual((st, body["reason"]), (404, "NotFound"))
            self.assertEqual(get(k.url("/apis/nothing"))[0], 404)

    def test_every_error_mode_answers_a_status_object_with_the_matching_code(self):
        for mode, code in (("unauthorized", 401), ("forbidden", 403), ("broken", 500)):
            with cluster.StubKubeApi(mode=mode) as k:
                st, body = get(k.url("/api/v1/pods"))
                self.assertEqual((st, body["kind"], body["code"]), (code, "Status", code), mode)

    def test_a_write_is_refused_and_recorded(self):
        with cluster.StubKubeApi() as k:
            self.assertEqual(get(k.url("/api/v1/namespaces/default/pods"), "POST")[0], 405)
            self.assertTrue(k.saw("POST", "pods$"))

    @unittest.skipUnless(shutil.which("kubectl"), "no kubectl on this host")
    def test_a_real_kubectl_reads_pods_and_sees_the_pending_one_and_the_error_text(self):
        with cluster.StubKubeApi() as k:
            r = subprocess.run(["kubectl", "--server=http://127.0.0.1:%d" % k.port, "--request-timeout=10s", "get", "pods", "-A", "-o", "name"], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(sorted(r.stdout.split()), ["pod/broken-0", "pod/coredns-0", "pod/hello-0"])
        with cluster.StubKubeApi(mode="forbidden") as k:
            r = subprocess.run(["kubectl", "--server=http://127.0.0.1:%d" % k.port, "--request-timeout=10s", "get", "pods"], capture_output=True, text=True, timeout=60)
            self.assertNotEqual(r.returncode, 0)
            self.assertIn("forbidden", r.stderr.lower())


if __name__ == "__main__":
    unittest.main()
