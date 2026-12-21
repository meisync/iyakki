#!/usr/bin/env python3
"""Print the manifests (PVC + Job) for the aarch64 engine build in a developer namespace (F-BROW-107).
  pi5-engine-job.py pvc | job [JOBS]      the claim `engine-build` (100Gi: the namespace quota) | the restartable Job `engine-build-N`
The pod must satisfy the restricted pod security level (uid 10001, no capabilities); the tools it lacks are unpacked into the claim by
dist/webview/pi5-engine-job.sh. Load the source first: `iyakki dev kube load engine-build --tar SRC.tar --to src --uid 10001`."""
import json, os, sys
CLAIM = "engine-build"
def pvc():
    return {"apiVersion": "v1", "kind": "PersistentVolumeClaim", "metadata": {"name": CLAIM},
            "spec": {"accessModes": ["ReadWriteOnce"], "resources": {"requests": {"storage": "100Gi"}}}}
def job(jobs="3", name="engine-build"):
    sc = {"allowPrivilegeEscalation": False, "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}}
    return {"apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": name}, "spec": {
        "backoffLimit": 6, "template": {"spec": {
            "restartPolicy": "OnFailure",
            "securityContext": {"runAsNonRoot": True, "runAsUser": 10001, "runAsGroup": 10001, "fsGroup": 10001, "seccompProfile": {"type": "RuntimeDefault"}},
            "containers": [{"name": "build", "image": "rust:1.99", "workingDir": "/w/src", "command": ["/bin/bash", "/w/src/dist/webview/pi5-engine-job.sh"],
                            "env": [{"name": "JOBS", "value": jobs}, {"name": "ENGINE_VERSION", "value": os.environ.get("ENGINE_VERSION", "2026.12-1")}, {"name": "ENGINE_V3D", "value": "1"}],
                            "resources": {"requests": {"cpu": "3", "memory": "7Gi"}, "limits": {"cpu": "4", "memory": "10Gi"}},
                            "securityContext": sc, "volumeMounts": [{"name": "v", "mountPath": "/w"}]}],
            "volumes": [{"name": "v", "persistentVolumeClaim": {"claimName": CLAIM}}]}}}}
if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "pvc": print(json.dumps(pvc()))
    elif what == "job": print(json.dumps(job(*sys.argv[2:4])))
    else: raise SystemExit(__doc__)
