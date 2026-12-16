"""Round 13 lane lenovo-105 (2026-12-15): the CLUSTER rows on the Lenovo, which has a real managed k3s (one node, Lemonade running): K8S (cluster switcher,
`use in the AI IDE`, Launch cloud mode form), Settings > Clusters (the cluster's log: select and copy), Settings > Cluster registry (the row menu, test
connection, details, add forms, Advanced) and Settings > Platform services (the deploy wizard up to the exact plan, the connect form).
Nothing is applied: forms are cancelled, the deploy plan is cancelled (no namespace is made), Advanced is flipped and flipped back. Loaded by
builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def has(st, text):
    return any(text in x for x in st.dump)


def has_re(st, pattern):
    return any(re.search(pattern, x) for x in st.dump)


def open_tile(t, group, tile, app):
    t.dev.go_home()
    t.dev.click("group " + group)
    time.sleep(1.0)
    if not devui.wait_button(t.dev, tile):
        raise Skip("no %s tile in this build" % tile)
    t.dev.click(tile)
    st = t.dev.wait_for(app=app, timeout=20)
    time.sleep(1.5)
    return st


def settings_page(t, query, page):
    """Settings with the sidebar search filled, then the named page."""
    t.dev.go_home()
    t.dev.key("s")  # on Home `s` is the Settings shortcut (allowed by the guard)
    st = t.dev.wait_for(app="Settings", timeout=20)
    time.sleep(1.5)
    t.dev.text(query)
    time.sleep(1.5)
    t.dev.click(page)
    time.sleep(2.5)
    return t.dev.state()


def wait_text(t, pattern, timeout=15):
    """The runner's own wait on the screen text (no fixed sleep)."""
    end = time.time() + timeout
    while time.time() < end:
        st = t.dev.state()
        if has_re(st, pattern):
            return st
        time.sleep(0.5)
    return t.dev.state()


@scenario("r13-k8s-switcher-handover-cloud-form", devices=("real",), restore="the picker chooses the same cluster again, the hand-over names the same cluster the IDE already used, the cloud form is cancelled (nothing is sent)",
          proves=(), doc="K8S on a computer with a real k3s: the cluster switcher page lists the real cluster, choosing it says which cluster is shown; `use in the AI IDE` says the IDE uses it; the Launch cloud mode form opens")
def k8s_switcher(t):
    open_tile(t, "Build", "K8S", "K8S")
    st = wait_text(t, r"\d+ pods")
    t.shot("pods", st)
    t.check("k8s: the real cluster lists its pods (kube-system and the Lemonade pod)", has(st, "coredns") and has(st, "lemonade"))
    t.dev.key("c")
    st = wait_text(t, r"Choose a cluster")
    t.shot("switcher", st)
    t.check("switcher (key c): `Choose a cluster` lists the managed cluster with `Running`", has(st, "Choose a cluster") and has(st, "Running"))
    t.dev.click("Dev cluster (managed k3s)")
    st = wait_text(t, r"Showing cluster")
    t.shot("switched", st)
    t.check("switcher: choosing it says `Showing cluster ...` and the pods are read again", has(st, "Showing cluster") and has(st, "coredns"))
    t.dev.key("i")
    st = wait_text(t, r"Use this cluster in the AI IDE\?")
    t.shot("use-in-ide-card", st)
    t.check("use in the AI IDE (key i): a card asks first and says the core checks and records it", has(st, "Use this cluster in the AI IDE?") and has(st, "records it"))
    t.dev.click("Use in the AI IDE")
    st = wait_text(t, r"The AI IDE now uses cluster")
    t.shot("use-in-ide-done", st)
    t.check("use in the AI IDE: the page says `The AI IDE now uses cluster ...`", has(st, "The AI IDE now uses cluster"))
    t.dev.key("L")
    st = wait_text(t, r"Launch cloud mode")
    t.shot("cloud-form", st)
    t.check("Launch cloud mode (key L): the form has Tenant, Image, Vault, Vault address, Push the image to and Routes", all(has(st, x) for x in ("Tenant", "Image", "Vault address", "Push the image to", "Routes")))
    t.dev.text("r13test")
    t.dev.click("Preview")
    st = wait_text(t, r"unavailable|Launch cloud mode\?", timeout=10)
    t.shot("cloud-preview", st)
    t.note("KI-22003: Preview answers `unavailable: this core does not serve this call` on this image (the CloudKit is the quiet default of the UI program); F-SDK-2100 stays 50")
    t.check("Launch cloud mode: Preview answers (a plan card or the refusal in words; nothing is sent either way)", has(st, "unavailable") or has(st, "Launch cloud mode?"))
    if t.dev.state().widget("Cancel"):
        t.dev.click("Cancel")
    time.sleep(1.0)


@scenario("r13-settings-clusters-log-select-copy", devices=("real",), restore="the log is closed; the clipboard holds the copied lines",
          proves=(), doc="Settings > Clusters on a computer with a real k3s: the cluster's log is real, Ctrl+A and Ctrl+C copy it and say how many characters, a finger drag selects a part")
def clusters_log(t):
    st = settings_page(t, "cluster", "Clusters")
    t.shot("clusters", st)
    t.check("clusters: the managed cluster says `running, native k3s` with a version and the Stop, Restart, Logs buttons", has_re(st, r"running, native k3s") and st.widget("Logs") is not None and st.widget("Restart") is not None)
    t.dev.click("Logs")
    st = wait_text(t, r"The cluster's log")
    time.sleep(2.0)
    t.shot("log", t.dev.state())
    st = t.dev.state()
    t.check("log: real kubelet lines are shown", has_re(st, r"\d{4} \d+:\d+:\d+\.\d+ \d+ \w+\.go:\d+\]"))
    t.dev.chord("ctrl+a")
    t.dev.chord("ctrl+c")
    st = wait_text(t, r"Copied \d+ characters")
    t.shot("copied-all", st)
    t.check("log: Ctrl+A then Ctrl+C says `Copied N characters.` for the whole log", has_re(st, r"Copied \d{4,} characters"))
    t.dev.click("Close")
    time.sleep(1.0)
    t.dev.click("Logs")
    st = wait_text(t, r"The cluster's log")
    time.sleep(2.0)
    t.dev.drag(520, 232, 1400, 300, ms=800, finger=True)
    time.sleep(0.8)
    t.dev.chord("ctrl+c")
    st = wait_text(t, r"Copied \d+ characters")
    t.shot("copied-part", st)
    m = [re.search(r"Copied (\d+) characters", x) for x in st.dump]
    n = [int(x.group(1)) for x in m if x]
    t.check("log: a finger drag over a few lines selects a part, and Ctrl+C copies fewer characters than the whole log", bool(n) and 0 < n[0] < 5000, n)
    t.dev.click("Close")


@scenario("r13-settings-cluster-registry-real", devices=("real",), restore="Advanced is flipped back off; the add forms are cancelled; Hide from users on the built-in row changes nothing",
          proves=("F-SDK-9201",), doc="Settings > Cluster registry on a computer with a real k3s: the real row, the row menu, the connection test, the detail line, the add forms with the cost warning, Advanced on and off")
def registry_real(t):
    st = settings_page(t, "cluster", "Cluster registry")
    t.shot("registry", st)
    t.check("registry: the built-in row `This machine` is active and says `running` with a version and `1/1 nodes ready`", has(st, "This machine") and has(st, "active") and has_re(st, r"running · v\d+\.\d+\.\d+.* 1/1 nodes ready"))
    t.dev.click("More (This machine)")
    time.sleep(1.2)
    st = t.dev.state()
    t.shot("row-menu", st)
    t.check("registry: the row menu offers Rename, Test connection, Hide from users, Details and Remove", all(st.widget(x + " (This machine)") is not None for x in ("Rename", "Test connection", "Hide from users", "Details", "Remove")))
    t.dev.click("Test connection (This machine)")
    st = wait_text(t, r"is on this machine")
    t.check("registry: the connection test says the built-in cluster is read from its own supervisor", has(st, "its status is read from its own supervisor"))
    t.dev.click("More (This machine)")
    time.sleep(1.0)
    t.dev.click("Details (This machine)")
    st = wait_text(t, r"This machine: running")
    t.shot("detail", st)
    t.check("registry: Details says the real version and the nodes ready", has_re(st, r"This machine: running · v\d+\.\d+\.\d+.* 1/1 nodes ready"))
    t.dev.click("Add remote cluster")
    st = wait_text(t, r"Kubeconfig file or vault entry")
    t.shot("add-remote", st)
    t.check("add remote: the form asks for a Name and a Kubeconfig file or vault entry, with a Browse button", has(st, "Name") and has(st, "Kubeconfig file or vault entry") and st.widget("Browse for Kubeconfig file or vault entry") is not None)
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.dev.click("Add local cluster")
    st = wait_text(t, r"Add a local cluster")
    t.shot("add-local", st)
    t.check("add local: the cost warning is on the form", has(st, "A local cluster uses memory and processor time on this computer while it runs."))
    t.dev.click("Cancel")
    time.sleep(1.0)
    t.dev.click("Advanced")
    st = wait_text(t, r"Advanced: more local clusters are allowed")
    t.on_restore(lambda: t.dev.click("Advanced") if has(t.dev.state(), "Advanced: more local clusters are allowed") else None, "Advanced back off")
    t.check("advanced: on says more local clusters are allowed and repeats the cost", has(st, "Advanced: more local clusters are allowed") and has(st, "memory and processor time"))
    t.dev.click("Advanced")
    st = wait_text(t, r"Advanced is off")
    t.check("advanced: off says `the usual number of local clusters`", has(st, "Advanced is off: the usual number of local clusters."))
    t.dev.click("More (This machine)")
    time.sleep(1.0)
    t.dev.click("Hide from users (This machine)")
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("hide-builtin", st)
    # KI-22001: before the fix the page said `This machine is hidden to users.` although the registry keeps the built-in row visible
    t.check("hide from users on the built-in row does not claim it is hidden (fixed in code: `always visible to users`; the image of 2026-12-14 still says hidden)", not has(st, "is hidden to users") or has(st, "always visible"), [x for x in st.dump if "users" in x])


@scenario("r13-settings-platform-services-plan", devices=("real",), restore="the plan card and the options form are cancelled; no namespace is made in the cluster",
          proves=("F-SDK-9971",), doc="Settings > Platform services on a computer with a real k3s: Gitea and the private store (not installed), Details, Deploy with options (cluster choice, the form made from the service's schema), the exact plan, Connect an existing service")
def platform_plan(t):
    st = settings_page(t, "cluster", "Platform services")
    t.shot("platform", st)
    t.check("platform: Gitea and Private store are listed as not installed", has(st, "Gitea") and has(st, "Private store") and has(st, "not installed"))
    t.dev.click("More (Gitea)")
    time.sleep(1.0)
    t.dev.click("Details (Gitea)")
    st = wait_text(t, r"A light self-hosted git service")
    t.check("platform: Details says what Gitea is", has(st, "A light self-hosted git service"))
    t.dev.click("More (Gitea)")
    time.sleep(1.0)
    t.dev.click("Deploy with options (Gitea)")
    st = wait_text(t, r"Deploy on which cluster\?")
    t.shot("cluster-choice", st)
    t.check("deploy wizard: asks `Deploy on which cluster?` and says the exact plan comes next", has(st, "Deploy on which cluster?") and has(st, "you see the exact plan next"))
    t.dev.click("Save")
    st = wait_text(t, r"Options of gitea on k3s")
    t.shot("options", st)
    t.check("deploy wizard: the options form is made from the service's schema (Namespace, Version, Storage size, Exposure, Admin user, Mirror images)", all(has(st, x) for x in ("Namespace", "Version", "Storage size", "Exposure", "Admin user", "Mirror images")))
    t.dev.click("Save")
    st = wait_text(t, r"Wait until ready", timeout=30)
    time.sleep(1.5)
    st = t.dev.state()
    t.shot("exact-plan", st)
    t.check("deploy wizard: the exact plan names kubectl steps, the Secret made in the vault, the image, the storage and what it exposes", has_re(st, r"create namespace iyakki-gitea") and has_re(st, r"Gitea admin password") and has_re(st, r"IMAGES") and has_re(st, r"WHAT IT EXPOSES"))
    t.check("deploy wizard: the plan card offers Deploy and Cancel", st.widget("Deploy") is not None and st.widget("Cancel") is not None)
    t.dev.click("Cancel")
    time.sleep(1.5)
    t.dev.click("Connect an existing service")
    st = wait_text(t, r"Connect to a service that already runs")
    t.shot("connect-existing", st)
    t.check("connect an existing service: Address, Access token (goes to the vault), Where it runs and Namespace", all(has(st, x) for x in ("Address", "Access token", "Where it runs", "Namespace")))
    t.dev.click("Cancel")
