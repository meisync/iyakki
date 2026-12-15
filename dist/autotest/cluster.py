#!/usr/bin/env python3
"""F-QA-21: the autotest `cluster` profile.

What a real k3s inside the guest needs, found 2026-12-05 on the RC4 lean image (see docs/development/AUTOTEST.md, "The cluster profile"):
  * the image carries NO k3s, kubectl, podman or containerd: IYAKKI downloads k3s itself, only on request, after an approval card, into `<data>/k3s-dev/`
    (crates/iyakki-agent/src/k3sdev.rs; the vendor's release and checksum file come from the internet) and every kube call goes through the `kubectl` of that k3s;
  * the developer interface cannot write into `<data>/k3s-dev/` (files push reaches only the account's folders and /tmp/iyakki-dev), so a stand-in k3s cannot be seeded.
So the profile does two honest things: it boots the guest with the RAM and CPUs a real k3s needs (PROFILE), and it provides a stub Kubernetes API server on the host
(StubKubeApi, the same fixed-address route as the net fakes) that answers real REST calls: discovery, namespaces, nodes, pods, events, with the error cases the
product must word well (401, 403, 404, 500, a slow answer). It proves what the product does with a cluster's ERRORS and with a kubeconfig, not a running k3s.
The real-k3s case still needs the guest's internet access for the install flow, an approved install card, and about 6 GB of RAM and 40 s to 3 min to Ready.
"""
import json
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import netfakes  # noqa: E402

PROFILE = {"mem_mb": 6144, "smp": 4, "disk_gb": 16, "needs": "k3s download at install time (internet), an approval card, 6 GB RAM"}


def _list(kind, api, items):
    return {"kind": kind + "List", "apiVersion": api, "metadata": {"resourceVersion": "1"}, "items": items}


def _meta(name, ns=None, **kw):
    m = {"name": name, "uid": "uid-" + name, "resourceVersion": "1", "creationTimestamp": "2026-12-01T00:00:00Z"}
    if ns:
        m["namespace"] = ns
    m.update(kw)
    return m


def default_objects():
    nodes = [{"kind": "Node", "apiVersion": "v1", "metadata": _meta("iyakki-node"),
              "status": {"conditions": [{"type": "Ready", "status": "True"}], "nodeInfo": {"kubeletVersion": "v1.31.4+k3s1", "osImage": "IYAKKI", "kernelVersion": "6.12"},
                         "addresses": [{"type": "InternalIP", "address": "10.0.2.15"}]}}]
    pods = [{"kind": "Pod", "apiVersion": "v1", "metadata": _meta(n, ns), "spec": {"nodeName": "iyakki-node", "containers": [{"name": "main", "image": img}]},
             "status": {"phase": ph, "containerStatuses": [{"name": "main", "ready": ph == "Running", "restartCount": rc, "image": img, "imageID": "", "state": {}}]}}
            for n, ns, img, ph, rc in (("coredns-0", "kube-system", "coredns:1.11", "Running", 0), ("hello-0", "default", "hello:latest", "Running", 0), ("broken-0", "default", "missing:latest", "Pending", 3))]
    namespaces = [{"kind": "Namespace", "apiVersion": "v1", "metadata": _meta(n), "status": {"phase": "Active"}} for n in ("default", "kube-system")]
    events = [{"kind": "Event", "apiVersion": "v1", "metadata": _meta("broken-0.1", "default"), "type": "Warning", "reason": "Failed", "message": "Failed to pull image \"missing:latest\"",
               "involvedObject": {"kind": "Pod", "name": "broken-0", "namespace": "default"}, "count": 3}]
    return {"nodes": nodes, "pods": pods, "namespaces": namespaces, "events": events}


class StubKubeApi(netfakes.Fake):
    """A Kubernetes API server stand-in on the host: GET reads only (a write is 405, like a read-only account would meet 403). `mode` makes the error cases:
    `ok`, `unauthorized` (401), `forbidden` (403), `broken` (500), `slow` (answers after `delay` s)."""
    kind = "kubeapi"

    def __init__(self, objects=None, mode="ok", delay=0.0, port=0):
        super().__init__(port)
        self.objects, self.mode, self.delay = objects or default_objects(), mode, delay

    def status(self, code, reason, msg):
        return code, {"Content-Type": "application/json"}, json.dumps({"kind": "Status", "apiVersion": "v1", "metadata": {}, "status": "Failure", "message": msg, "reason": reason, "code": code}).encode()

    def respond(self, method, path, query, headers, body):
        if self.delay:
            time.sleep(self.delay)
        if self.mode == "unauthorized":
            return self.status(401, "Unauthorized", "Unauthorized")
        if self.mode == "forbidden":
            return self.status(403, "Forbidden", "pods is forbidden: User \"system:anonymous\" cannot list resource \"pods\" in API group \"\" at the cluster scope")
        if self.mode == "broken":
            return self.status(500, "InternalError", "the stub API server is set to answer 500")
        if method != "GET":
            return self.status(405, "MethodNotAllowed", "the stub API server is read only")
        j = lambda o: (200, {"Content-Type": "application/json"}, json.dumps(o).encode())  # noqa: E731
        p = path.rstrip("/") or "/"
        if p == "/version":
            return j({"major": "1", "minor": "31", "gitVersion": "v1.31.4+k3s1", "platform": "linux/amd64"})
        if p in ("/api", ):
            return j({"kind": "APIVersions", "versions": ["v1"], "serverAddressByClientCIDRs": []})
        if p == "/apis":
            return j({"kind": "APIGroupList", "apiVersion": "v1", "groups": []})
        if p == "/api/v1":
            return j({"kind": "APIResourceList", "groupVersion": "v1", "resources": [
                {"name": "namespaces", "singularName": "", "namespaced": False, "kind": "Namespace", "verbs": ["get", "list"]},
                {"name": "nodes", "singularName": "", "namespaced": False, "kind": "Node", "verbs": ["get", "list"]},
                {"name": "pods", "singularName": "", "namespaced": True, "kind": "Pod", "verbs": ["get", "list"], "shortNames": ["po"]},
                {"name": "events", "singularName": "", "namespaced": True, "kind": "Event", "verbs": ["get", "list"], "shortNames": ["ev"]}]})
        m = re.match(r"^/api/v1/(?:namespaces/([^/]+)/)?(namespaces|nodes|pods|events)(?:/([^/]+))?$", p)
        if not m:
            return self.status(404, "NotFound", "the server could not find the requested resource")
        ns, kind, name = m.groups()
        items = self.objects.get(kind, [])
        if ns and kind != "namespaces":
            items = [o for o in items if o["metadata"].get("namespace") == ns]
        if name:
            for o in items:
                if o["metadata"]["name"] == name:
                    return j(o)
            return self.status(404, "NotFound", '%s "%s" not found' % (kind, name))
        return j(_list(items[0]["kind"] if items else kind.title(), "v1", items))


netfakes.FAKES["kubeapi"] = StubKubeApi   # the stub is one more fake of the net profile: same fixed address, same request log
