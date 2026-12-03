# Slice 3 triage (88 rows), read-only, 2026-11-25

Read: AUTOTEST.md, F-SKIN-07a, F-UPD-06, F-K8S-18, F-LOOK-01, F-LAB-01, F-SETUP-14, F-LINAPP-06, F-IDE-09 scenarios, the FEATURES.md Feature and Notes cells of all 88 rows, and the Rust sources named below.
Finding: almost every row of this slice is "fakes only" on a cluster, a model server, a homeserver, real hardware or a library with no screen. Strict result: **no row is class A**. The few B rows have one visible clause each; their `not-covered` list stays non-empty, so each needs a sub-row split (`<ID>a` visible, `<ID>b` API) before it can reach 70 (AUTOTEST.md "Row splitting").
Route words: `group X` = `click group X`; Home group labels are Ask & Create, Build, Media, Data, Devices & System, Apps (crates/iyakki-shell/src/launcher.rs:45-50). Settings opens with `key s`. The `text` verb exists in devtest (dist/devtest/builtin_scenarios.py:364) but no committed scenario uses it yet, and the OCR misses blue button pills (AUTOTEST.md batch F: use `skip-unless-button`).

| ROW | class | target | route to the screen | expectations (verified strings) | precondition | note |
|---|---|---|---|---|---|---|
| F-IDE-24 | B | qemu | open a `.md` file in the EDIT tile (the IDE shares the code) | toolbar button `Edit` when previewing, `Preview` when editing: crates/iyakki-apps/src/apps/edit.rs:1635 (`skip-unless-button Edit`; button is blue, OCR will not see it) | a `.md` file in the scratch home (no way to seed one found; needs a runner pre-step or the Files tile) | Visible clause only: rendered preview plus Edit button. Wheel, keys, Find/Go to line, review, IDE-embedded behaviour, "Edit tile unchanged" stay unit. Route to open a file not verified. Split a/b. |
| F-INBOX-04 | C | - | - | - | cloud tenant volume, fan-out worker, SMTP/webhook | Tenant service code on fakes; no guest screen. |
| F-INBOX-05 | C | - | - | - | cloud tenant, clock | Pure timer code on a passed-in clock. |
| F-INBOX-06 | C | - | - | - | real SMTP/https server, tenant config | Network side never run; needs a fake mail server (no `net` profile). |
| F-INBOX-07 | C | browser (maybe) | - | - | cloud tenant web service with sign-in, WebSocket | Web API of the tenant service; the browser harness (dist/browsertest) has no tenant. F-INBOX-08 is the only browser scenario for the bell. |
| F-INST-11 | C | - | - | - | Linux desktop with polkit and the egui window | Separate `iyakki-gui` workspace; a QEMU guest of the IYAKKI image does not run it. |
| F-INST-16 | B | qemu | `group Devices & System`, STORE, Setup, then the Cluster chip (quickinstall.rs:149; F-SETUP-14 clicks a chip named `Data`, check which chip holds the card), scroll | card title `SeaweedFS (object storage, S3)`: crates/iyakki-shared/src/quickinstall.rs:323 | none (nothing installed) | Only "the card is there". Pod, limits, keys, vault records, remove stay unit/cluster. Same shape as F-SETUP-14. Weak: proves less than a clause; split needed. |
| F-INST-17 | B | qemu | as F-INST-16 | card title `RustFS (object storage, S3, Rust, young)`: quickinstall.rs:324 | none | As F-INST-16 (the "young and alpha" label is in the title). |
| F-INST-20 | C | - | - | - | chat model (scripted), cluster | Chat tools `quick_install_status`, `quick_uninstall`: reachable only by a model; no fake model in a guest. |
| F-INST-22 | B | qemu | as F-INST-16, chip `Local models` (quickinstall.rs:356, Group titles :149ff) | card title `Ollama`: quickinstall.rs:331 | none | Very weak (the word also appears elsewhere); namespace, claim, limits, GPU patch need a cluster. Prefer C unless the owner wants a "card present" row. |
| F-INST-23 | C | - | - | - | an existing host Ollama, a k3s cluster | Buttons "Move into the cluster" (store_setup_view.rs:455) only appear with a host Ollama. |
| F-INST-24 | C | - | - | - | chat model, cluster | Chat tools only. |
| F-JOBS-04 | C | - | - | - | a real Claude Code session | The Notes say it was never tried with the vendor program; third-party tool is installer-only. |
| F-K3S-29 | C | - | - | - | running dev k3s cluster, Services of type NodePort | Supervisor loop on `kubectl`; the guest has no cluster. |
| F-K3S-30 | C | - | - | - | Podman variant of k3s, clock jump | Needs podman and a cluster. |
| F-K8S-02 | C | - | - | - | docker/podman, k3s, registry | Deploy flow on a cluster. |
| F-K8S-06 | C | - | - | - | k3s, podman/docker registry | Applies to a cluster. |
| F-K8S-08 | C | - | - | - | k3s cluster with an IYAKKI namespace | Teardown dialog (key T) needs a cluster. |
| F-K8S-10 | C | - | - | - | docker, cluster, test frameworks | Build and Job runs. |
| F-K8S-15 | C | - | - | - | a pod with a service-account token, vault kubeconfig | In-cluster mode. |
| F-K8S-25 | B | qemu | `group Build`, click `K8S` (tile label `K8S`, sub `Explore the cluster`: crates/iyakki-shell/src/shell.rs:669) | the managed-cluster state text `Not set up`: crates/iyakki-tile-k8s/src/tile.rs:109 (not verified that it is on the first screen) | none | Visible clause: the tile opens and draws. The clauses that make the row (columns at wide/medium/phone widths, 800x480 to 1920x1080, half-screen pane, wheel, keys) need other window sizes than the runner's one; they stay unit. Low confidence; split needed. |
| F-K8S-26 | C | - | - | - | exec/port-forward/YAML on a cluster | "Later" list; custom-resource browsing is a data layer on fake kubectl. |
| F-K8S-27 | C | - | - | - | a cluster that restarts or drops connections, timing (25 s, backoff 2..15 s) | Fakes with a moved clock; a soak. |
| F-K8S-31 | C | - | - | - | k3s with a Gitea in `iyakki-gitea` | Needs a cluster. |
| F-KBD-08 | C | - | - | - | monitor with DDC/CI, `/dev/i2c-*`, kernel `i2c-dev` | Real hardware and a kernel rebuild. |
| F-KBD-13 | C | - | - | - | a T2 Mac with a Touch Bar | Hardware; the Notes say the device was never tried. |
| F-KBD-14 | C | - | - | - | a T2 Mac with a Touch Bar | Hardware. |
| F-LAB-02 | C | - | LAB tile opens (F-LAB-01 covers the tabs) | - | an image model server | Making, logging, saving, Compare and Cancel need a model server; no fake server profile. |
| F-LAB-03 | C | - | - | - | a vision model server, camera | As F-LAB-02. |
| F-LAUNCH-25 | C | - | - | - | a non-default Look that lists `network` and `apps` (Look import has no screen: F-LOOK-02 says the editor is not done) | Default Look draws neither item (Notes). No way to install a Look from a screen. |
| F-LDR-07 | C | - | - | - | the loader's EFI folder, power-cut conditions, a real update on a Mac | Boot-loader files on an ESP; a runner has no verb to run an update on the ESP. |
| F-LINAPP-07 | B | qemu | `group Build`, click `CLI` (launcher.rs:16 lists CLI in Build), type `linux releases`, Enter (`text` then `key Enter`; neither used by a committed scenario yet) | `Debian 12 (bookworm)`, `Ubuntu 24.04 LTS (noble)`: crates/iyakki-shared/src/linuxapps_dist.rs:36,39 (output built at crates/iyakki-agent/src/cli_linux.rs:71) | scratch guest account must be allowed by role (cli_linux.rs:30 "not permitted for your role") | Visible clause: `linux releases` and `linux` with no sandboxes (cli_linux.rs:63 `no sandboxes yet: ...`). New/use/apt/net/mount/import need a downloaded rootfs and namespaces; they stay unit. Split a/b. |
| F-LINAPP-08 | C | - | - | - | a sandbox (downloaded rootfs), AI IDE workspace with `"sandbox"` | Needs the rootfs download. |
| F-LINAPP-12 | C | - | - | - | sandbox with an X server, RFB, a graphical program | Real run is in docs/LINUX-WINDOWS.md section 8 (on a dev PC). |
| F-LINAPP-14 | C | - | - | - | k3s cluster, OCI import | Cluster fallback runtime. |
| F-LINAPP-16 | C | - | - | - | a sandbox archive, a cluster to import into | Library `ocipush_root.rs`; no screen. |
| F-LINWIN-01 | C | - | - | - | an RFB server (Xvnc) | Library (`iyakki-rfb`); the ignored test already ran against a real Xvnc on a PC. |
| F-LINWIN-05 | C | - | - | - | sandbox, process tree, namespaces | Sandbox command line and cleanup; no screen. |
| F-LOOK-02 | C | - | - | - | - | Parser/format library; no Settings editor or import yet (Notes). F-LOOK-01 is the visible page. |
| F-LOOK-03 | C | - | - | - | - | Validation library; the shell wiring is unit tested (accessibility override, text over wallpaper). A screen cannot feed it a bad Look. |
| F-LOSS-03 | C | qemu (possible later) | - | the sentence "the IYAKKI drive is not available" is in `scope::explain_io` | the guest's IYAKKI drive made unhealthy during a session; dist/qemu/drive-loss-test.sh does this as a selftest, no scenario verb exists | D-like: a QEMU monitor `device_del` step could do it; then B (one app error line). Not provable today. |
| F-MEDIA-04 | C | - | - | - | a chat model, a player | Chat tools. |
| F-MODELHOST-04 | C | - | - | - | k3s, a real Mac model host | Needs a cluster and a pod. |
| F-MODELHOST-05 | C | - | - | - | Lemonade server with an Omni collection | Buttons `Use all parts…` / `Undo Use all parts` (settings_lemonade.rs:47-48) appear only with one. |
| F-MODELPICK-01 | C | - | Ctrl+P in Chat | scratch guest only shows the error `No models yet. Open Settings → Models, add a provider and press t to fetch its model list.` (chat.rs:2655), not the picker | provider with a model list (no fake model server/`net` profile) | Wheel, scroll bar, search need a long list. Becomes B if a runner pre-step seeds providers. |
| F-MODELPICK-02 | C | - | as above | - | providers in several zones, recent choices | Groups need configured providers. Same as F-MODELPICK-01. |
| F-MSG-02 | C | - | - | - | a Matrix homeserver | Fake homeserver in-process only; no `net` profile. |
| F-MSG-04 | C | - | - | - | flow with a notify node, Matrix | As F-MSG-02. |
| F-NET-07 | C | - | - | - | WiFi adapter and access point | The visible Settings page is already `F-NET-07a`. A QEMU guest has no WiFi. |
| F-NET-07b | C | - | - | - | WiFi adapter, supplicant | By definition the API/rule part (split 2026-11-24); unit tests only. |
| F-NET-15 | C | - | - | - | a machine with a Thunderbolt bus and a runtime-suspended xHCI | dist/qemu/usb-awake-test.sh is a selftest with a fake bus; the claim is about the Mac mini. |
| F-NET-27 | C | - | - | - | Bluetooth headphones/phone with AVRCP | Hardware. |
| F-NVIDIA-01 | C | - | - | - | an NVIDIA provider with a model list, fake server | Needs provider seeding; picker line `N models are hidden because your key cannot use them (show)` unverified on a screen. |
| F-NVIDIA-02 | C | - | Settings, Models, key K on an NVIDIA provider | confirm text starts `Check my models on` (settings_models.rs:236) | an NVIDIA provider with a key and a fake server | The dialog exists but the provider must be configured; probing needs the server. |
| F-PDF-06 | C | - | - | - | the Browser tile with a PDF page and the WPE engine | Needs a served PDF (no `net` profile) and the engine; printing proof is file based. |
| F-PDF-16 | C | - | - | - | - | PDF writer library (fonts, Thai breaks); output judged by unit tests. |
| F-PDF-18 | C | - | - | - | - | PDF reader library (CFF, RTL, tables). |
| F-QA-06 | C | - | - | - | - | Repo-level check of `legal/downloads.txt` by a cargo test; not a guest or screen. |
| F-QA-11 | C | - | - | - | - | Host commands `./run.sh dlmanifest verify/check`; not a guest. Impl 92. |
| F-RADIO-06 | C | - | - | - | an AAC stream, ffmpeg add-on (downloaded by a person) | Third-party tool is installer-only; no stream. |
| F-RADIO-07 | B | qemu | `group Media`, click `RADIO` (shell.rs:652; group Media: launcher.rs:47) | tab `Tamil` first (radio.rs:244); station `80’s Tamil Hits` is in the list (radio.rs:473; curly apostrophe: expect only `Tamil Hits`) | none | Visible clause only "built-in stations are listed"; the ten new station names were not identified. `radio_add` (bad addresses refused) stays unit. Weak; split needed. |
| F-RADIO-09 | C | - | RADIO, station with a certificate error | button `Review certificate… (t)` (radio.rs:561) appears only on that error | a local TLS station with a self-signed certificate (no fake-stream profile) | Dialog fields and pinning are unit; B if a runner can serve a bad-cert station on 10.0.2.2. |
| F-RADIO-10 | C | - | - | - | chat model, failing station | Chat tool and card. |
| F-RADIO-12 | C | - | - | - | AAC stream, ffmpeg add-on | Decoder choice logic; may be deprecated in favour of the add-on. |
| F-RADIO-16 | C | - | - | - | AAC stream, ffmpeg add-on | Library parts (ADTS, filterbank). |
| F-RAG-09 | C | - | - | - | a model, documents | Needs a model for grading; chat tool. |
| F-RAG-10 | C | - | - | - | - | Offline golden-set test run by cargo; not a screen. |
| F-RAG-14 | C | - | - | - | chat model, reranker | Chat tools; no fake model service profile. |
| F-RAG-15 | C | - | - | - | documents, a question | Retrieval logic. |
| F-RAG-16 | C | - | - | - | a web page to fetch | Chat tool `rag_add_page`; needs a web server. |
| F-RAG-18 | C | - | - | - | - | Retrieval logic. |
| F-REL-09 | B | qemu | boot the release image; no screen needed | `expect-sh cat /etc/iyakki-release ==> FIRMWARE=none` and `==> IMAGE_PROFILE=release` (dist/buildroot/board/iyakki/release-profile.sh:52-53,90); also `expect-sh ls /lib/firmware` and the other files its `verify` function checks (release-profile.sh:48-57) | an image built with `IYAKKI_IMAGE_PROFILE=release`; the pilot image is the default profile, so the check would FAIL on it. No `provided-by: program` (the base provides these files) | Row is about the image; the GPU guard on hardware and the first-boot inbox note (shell) are separate clauses. First-boot note: chat/inbox screen not verified. Becomes A for the root-fs clauses if a release image is built once from one commit and run twice. Notes say "no release image exists yet". |
| F-ROUTER-01 | B | qemu | `key s`, sidebar `Model router (experimental)` (settings.rs:300; admin tab, settings.rs:1124 area), Enter the page | `No models yet: add a provider in Settings, Models.` (settings_router.rs:329) and rows `Router`, `Strategy` (settings_router.rs:296-297) | scratch admin account, no providers | Visible clause is the empty registry page. The registry contents, abilities, zones need providers; the decision API is unit. Split a/b. |
| F-ROUTER-02 | B | qemu | as F-ROUTER-01 | row `Planner` with value `chosen by the strategy` (settings_router.rs:300) | none | Weak; plan, dependency order, run need models: unit. |
| F-ROUTER-04 | C | - | - | - | scripted models | Escalation rounds happen during a run; the page only shows `Rounds with the planner per step` (settings_router.rs:177, a form). Unit only. |
| F-ROUTER-05 | B | qemu | as F-ROUTER-01 | row `Strategy` and heading `Strategies` (settings_router.rs:297,348); built-in default named in router.rs:9 ("cheapest capable model; escalate on the second failure"; the exact page text of the default not read) | none | Visible: a strategy is shown and selectable (`s`). The sandboxed JavaScript strategy runs, selection per workspace/fleet: unit. Split a/b. |
| F-ROUTER-06 | B | qemu | as F-ROUTER-01 | rows `Farthest place` and `Budget of a run` (settings_router.rs:298-299) | none | Visible clause only (limits are shown); enforcement of zones/budgets and the decision log: unit. Split a/b. |
| F-ROUTER-09 | C | - | - | - | models, usage ledger lines | `answers in about N ms (M calls seen)` appears only with models and ledger. |
| F-ROUTER-13 | C | - | - | - | chat tool `router_strategy_set` with scope, workspace/fleet | No screen for it; WASM strategy, sample plugin "not built". |
| F-ROUTER-14 | B | qemu | as F-ROUTER-01 | row `Budget of a run` shows `tokens, ... calls; ... tries and ... planner rounds per step` (settings_router.rs:299); the per-day limit has no row seen | none | The `max_tokens_per_day` limit is a chat tool (`router_set`) and is not on the page I read. Prefer C unless the page shows the day limit. Low confidence. |
| F-SBX-03 | C | - | - | - | cluster, launcher, WASM | Executors on fakes. |
| F-SBX-05 | C | - | - | - | tenant pod, approvals | Cloud wiring. |
| F-SDK-140 | C | - | - | - | - | Core facet served in process only; "the contract socket answers `NoMedia`" (Notes), so `dev` cannot reach it. Unit tests on fake. |
| F-SDK-15 | C | - | - | - | cluster, flows, dash | Engine backends for tile-app bridges. |
| F-SDK-161 | C | - | - | - | - | Facet served in process only (Notes: socket answers `NoCameras`). |
| F-SDK-165 | C | - | - | - | chat model; camera | Chat tools `embedded_cameras_status/set` (chat_embedcameras.rs:12) and a Settings row whose page I could not find in `settings*.rs` (D for the Settings-row clause). |
| F-SDK-181 | C | - | - | - | - | Recipe files compiled by cargo tests; not a guest. |
| F-SDK-184 | C | - | - | - | - | `./run.sh app-check` is a host command (dist/sdk/app-check.py), not a guest. |

## Summary

- A: 0
- B: 13 (F-IDE-24, F-INST-16, F-INST-17, F-INST-22, F-K8S-25, F-LINAPP-07, F-RADIO-07, F-REL-09, F-ROUTER-01, F-ROUTER-02, F-ROUTER-05, F-ROUTER-06, F-ROUTER-14; F-ROUTER-14, F-K8S-25, F-INST-22 are low confidence)
- C: 75
- D: 0 (F-LOSS-03 and F-SDK-165 carry a D-like note but are filed C)
- not done: 0

Recommended order if the owner wants gain: F-REL-09 (needs one release-profile image, strongest, expect-sh only), then F-ROUTER-05/06 and F-LINAPP-07 (clear screen strings), then the "card present" rows only if the owner accepts weak sub-rows. Strings were checked in the source; none was checked on a rendered screen.
