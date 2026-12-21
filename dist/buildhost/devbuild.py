#!/usr/bin/env python3
"""Build or test on a paired IYAKKI computer's developer namespace (Lenovo, Mac mini): the source goes in as a tar, a Job runs cargo in the pod, the
target folder stays in the claim, so the second run is incremental.

  devbuild.py HOST WORKTREE -- cargo test -p iyakki-ui-sdk --lib

HOST is a paired device name (`iyakki dev devices`): the name `iyakki dev devices` shows (for example lenovo2 or macmini-disk). The worktree's tracked and untracked (not ignored) files are sent, so
uncommitted edits are built. Prints the tail of the pod's output and exits with cargo's exit code (3 if the run itself failed).
"""
import json, os, subprocess, sys, tempfile, time

CLIENT = os.environ.get("IYAKKI_CLIENT", "iyakki")  # the `iyakki` client that talks to the paired device
SIZES = {  # name: (requests cpu, limits cpu, jobs, claim size)
    "lenovo2": ("8", "12", "12", "80Gi"),
    "lenovo-ssd": ("8", "12", "12", "90Gi"),  # the 4 TB install: its claims live on the 400 GiB zstd build volume; the namespace allows 100 Gi of claims, 8 CPUs requested and 12 limit in all
    "lenovo3": ("8", "12", "12", "80Gi"),
    "iyakki": ("8", "12", "12", "80Gi"),  # the Legion Pro 5 16ARX8 under its device name `iyakki` (192.0.2.105, 2026-12-10); same quota as the other Lenovos  # the Legion Pro 5 16ARX8 (16 cpu, 16 GB), paired as lenovo3 on 2026-12-09; same quota as the other Lenovos
    "macmini-disk": ("5", "6", "6", "50Gi"),
    "hp-t7": ("8", "12", "12", "90Gi"),  # the HP Pavilion 16 under its device name hp-t7 (the same machine as hp-test)
    "hp-test": ("8", "12", "12", "90Gi"),  # the namespace quota of a developer cluster is 100 Gi of claims, 8 CPUs requested and 12 limits (the same on every machine): 14 cores and 32 GB RAM, so builds are limited by the quota, not by the machine  # the HP Pavilion 16: 14 cores, 32 GB, 915 GB free (owner 2026-12-03: it can build too)
}
# Space rules (no compression yet: the storage class is local-path on the machine's own disk and does not enforce the claim size, so a build could
# fill the disk that also holds the person's data): refuse to start when the machine has less than FREE_MIN_GB free, and remove the `target` folder
# before a run when it is above TARGET_CAP_GB. Artifacts are kept small: no debug information and no incremental folders in these Jobs.
FREE_MIN_GB = {"iyakki": 60, "lenovo-ssd": 100, "lenovo2": 60, "lenovo3": 60, "macmini-disk": 40, "hp-test": 150, "hp-t7": 150}
TARGET_CAP_GB = {"iyakki": 40, "lenovo-ssd": 60, "lenovo2": 40, "lenovo3": 40, "macmini-disk": 6, "hp-test": 80, "hp-t7": 80}
IMAGE = "rust:1.99"
# The claim. On a machine with the compressed build volume (the core's `build_volume_make`, F-SDK-7413) the dev cluster's local-path storage points at it, and a
# claim made AFTER that lands on it; the old claim `build` stays where it was made. So: the claim is `build-z` when the machine reports the volume mounted
# (`iyakki dev info` lists /var/lib/iyakki/buildvol), `build` otherwise (build uncompressed when the volume does not exist). DEVBUILD_CLAIM names a claim
# and always wins; DEVBUILD_COMPRESSED=0 or 1 says what the machine has without asking.
CLAIM_PLAIN = "build"
CLAIM_COMPRESSED = "build-z"
BUILDVOL_MOUNT = "/var/lib/iyakki/buildvol"
CLAIM = os.environ.get("DEVBUILD_CLAIM", CLAIM_PLAIN)


def dev(host, *args, timeout=900, check=False, input_text=None):
    p = subprocess.run([CLIENT, "dev", *args, "--device", host], capture_output=True, text=True, timeout=timeout, input=input_text)
    if check and p.returncode != 0:
        raise SystemExit(f"devbuild: `dev {' '.join(args[:3])}` failed: {(p.stdout + p.stderr).strip()[-400:]}")
    return p.returncode, (p.stdout + p.stderr)


def free_gb(host):
    """Free space (GB) of the machine's data volume as `iyakki dev info` reports it, or None when it cannot be read."""
    import re
    rc, out = dev(host, "info")
    m = re.search(r"mount\s+/var/lib/iyakki\s+\S+\s+([0-9.]+) (GB|TB) of [0-9.]+ (?:GB|TB) free", out)
    if not m:
        return None
    return float(m.group(1)) * (1000 if m.group(2) == "TB" else 1)


def pick_claim(env, info_text):
    """The claim to build in: the named one, else `build-z` on a machine whose `dev info` lists the mounted build volume, else `build`."""
    named = env.get("DEVBUILD_CLAIM")
    if named:
        return named
    forced = env.get("DEVBUILD_COMPRESSED")
    if forced in ("0", "1"):
        return CLAIM_COMPRESSED if forced == "1" else CLAIM_PLAIN
    import re
    if re.search(r"mount\s+" + re.escape(BUILDVOL_MOUNT) + r"(\s|$)", info_text or ""):
        return CLAIM_COMPRESSED
    return CLAIM_PLAIN


def pods(host):
    return dev(host, "kube", "mine", "get", "pods")[1]


def ensure_claim(host, cpu):
    rc, out = dev(host, "kube", "mine", "get", "pvc")
    if f"persistentvolumeclaim/{CLAIM}" in out or f"pvc/{CLAIM}" in out:
        return
    size = SIZES[host][3]
    manifest = [
        {"apiVersion": "v1", "kind": "PersistentVolumeClaim", "metadata": {"name": CLAIM}, "spec": {"accessModes": ["ReadWriteOnce"], "resources": {"requests": {"storage": size}}}},
        {"apiVersion": "v1", "kind": "Pod", "metadata": {"name": "holder"}, "spec": {"restartPolicy": "Never", "securityContext": {"runAsUser": 10001, "runAsGroup": 10001}, "containers": [{"name": "h", "image": "busybox:1.37", "command": ["sleep", "300"], "volumeMounts": [{"name": "v", "mountPath": "/w"}]}], "volumes": [{"name": "v", "persistentVolumeClaim": {"claimName": CLAIM}}]}},
    ]
    path = tempfile.mktemp(suffix=".json")
    json.dump(manifest, open(path, "w"))
    dev(host, "kube", "apply", "-f", path, check=True)
    for _ in range(40):
        time.sleep(3)
        if "holder" in pods(host) and "Running" in pods(host):
            break
    dev(host, "kube", "delete", "pod", "holder")
    for _ in range(40):
        time.sleep(3)
        if "holder" not in pods(host):
            break


def main():
    if "--" not in sys.argv or len(sys.argv) < 5:
        raise SystemExit(__doc__)
    host, tree = sys.argv[1], sys.argv[2]
    cmd = " ".join(sys.argv[sys.argv.index("--") + 1:])
    if host not in SIZES:
        raise SystemExit(f"devbuild: unknown host {host}; use one of {', '.join(SIZES)}")
    req, lim, jobs, _ = SIZES[host]
    t0 = time.time()
    free = free_gb(host)
    if free is not None and free < FREE_MIN_GB.get(host, 40):
        raise SystemExit(f"devbuild: {host}: only {free:.0f} GB free on the machine (the rule is at least {FREE_MIN_GB.get(host, 40)} GB): not starting; free space first")
    print(f"devbuild: {host}: {free if free is not None else '?'} GB free on the machine", flush=True)
    global CLAIM
    CLAIM = pick_claim(os.environ, dev(host, "info")[1])
    print(f"devbuild: {host}: claim {CLAIM} ({'compressed build volume' if CLAIM == CLAIM_COMPRESSED else 'plain storage'})", flush=True)
    tar = tempfile.mktemp(suffix=".tar", dir=os.environ.get("DEVBUILD_TMP") or None)
    listing = subprocess.run(["git", "-C", tree, "ls-files", "-co", "--exclude-standard", "-z"], capture_output=True, check=True).stdout
    subprocess.run(["tar", "-C", tree, "--null", "-T", "-", "-cf", tar], input=listing, check=True)
    print(f"devbuild: {host}: source {os.path.getsize(tar) >> 20} MiB", flush=True)
    ensure_claim(host, req)
    name = f"src-{os.getpid()}.tar"
    dev(host, "files", "push", tar, f"/tmp/iyakki-dev/{name}", "--force", check=True)
    os.unlink(tar)
    for _ in range(30):
        rc, out = dev(host, "kube", "load", CLAIM, "--tar", f"/tmp/iyakki-dev/{name}", "--to", "src")
        if rc == 0 or "still mounts" not in out:
            break
        time.sleep(5)
    # the unpacked source is in the claim now: the tar is not needed on the machine (it was left behind in /tmp/iyakki-dev, about 290 MB per run, and
    # filled the machine's staging folder on 2026-12-02; the next push said "No space left on device")
    dev(host, "files", "rm", f"/tmp/iyakki-dev/{name}")
    if rc != 0:
        raise SystemExit("devbuild: load failed: " + out.strip()[-400:])
    job = f"bld{os.getpid()}"
    cap = TARGET_CAP_GB.get(host, 25) * 1024
    trim = f'if [ -d /w/target ] && [ "$(du -sm /w/target | cut -f1)" -gt {cap} ]; then echo "target above {cap // 1024} GB: removed"; rm -rf /w/target; fi; '
    script = f"set -x; date +%T; {trim}cd /w/src; {cmd} 2>&1 | tail -n 400; echo BUILD-EXIT ${{PIPESTATUS[0]}}; echo \"target: $(du -sm /w/target | cut -f1) MB, claim: $(du -sm /w | cut -f1) MB\"; date +%T"
    manifest = [{"apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": job}, "spec": {"backoffLimit": 0, "ttlSecondsAfterFinished": 3600, "template": {"spec": {
        "restartPolicy": "Never", "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "fsGroup": 10001},
        "containers": [{"name": "build", "image": IMAGE, "workingDir": "/w/src", "command": ["/bin/bash", "-c"], "args": [script],
                        "env": [{"name": "HOME", "value": "/w/home"}, {"name": "CARGO_HOME", "value": "/w/home/.cargo"}, {"name": "CARGO_TARGET_DIR", "value": "/w/target"}, {"name": "CARGO_BUILD_JOBS", "value": jobs}, {"name": "CARGO_TERM_COLOR", "value": "never"}, {"name": "CARGO_INCREMENTAL", "value": "0"}, {"name": "CARGO_PROFILE_DEV_DEBUG", "value": "0"}, {"name": "CARGO_PROFILE_TEST_DEBUG", "value": "0"}],
                        "resources": {"requests": {"cpu": req, "memory": "6Gi"}, "limits": {"cpu": lim, "memory": "10Gi"}},
                        "securityContext": {"allowPrivilegeEscalation": False, "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}},
                        "volumeMounts": [{"name": "v", "mountPath": "/w"}]}],
        "volumes": [{"name": "v", "persistentVolumeClaim": {"claimName": CLAIM}}]}}}}]
    path = tempfile.mktemp(suffix=".json")
    json.dump(manifest, open(path, "w"))
    dev(host, "kube", "apply", "-f", path, check=True)
    print(f"devbuild: {host}: job {job} started after {int(time.time() - t0)} s", flush=True)
    status = ""
    for n in range(2000):
        time.sleep(5)
        # a job whose pod was refused (a namespace limit on CPU, memory or storage) never gets one: say so after a minute instead of waiting for it
        if n == 12 and job not in pods(host):
            dev(host, "kube", "delete", "job", job)
            raise SystemExit(f"devbuild: {host}: job {job} has no pod after 60 s (the namespace refused it: check `iyakki dev kube events -n <namespace>` for FailedCreate; limits are per container CPU and memory and the claim total)")
        rc, out = dev(host, "kube", "mine", "get", "jobs")
        line = next((l for l in out.splitlines() if job in l), "")
        if "succeeded 1" in line or "failed 1" in line:
            status = line
            break
    logs = ""
    for _ in range(5):
        rc, logs = dev(host, "kube", "mine", "logs", f"job/{job}", "--tail", "400")
        if "BUILD-EXIT" in logs:
            break
        time.sleep(3)
    print(logs.rstrip())
    dev(host, "kube", "delete", "job", job)
    code = 3
    for l in logs.splitlines():
        if l.startswith("BUILD-EXIT"):
            try:
                code = int(l.split()[1])
            except Exception:
                pass
    print(f"devbuild: {host}: done in {int(time.time() - t0)} s, exit {code} ({status.strip()[:60]})")
    sys.exit(code)


if __name__ == "__main__":
    main()
