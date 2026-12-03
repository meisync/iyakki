# K8S on the UI SDK, the read-only slice: migration notes (2026-11-28, lane 11)

Owner decision 2026-11-26: every app moves onto the UI SDK. K8S is the biggest of the remaining tiles (`crates/iyakki-tile-k8s`, about 4000 lines on `iyakki-cluster-model` and `iyakki-k8s-model`, plus the shell adapter and a 1800-line test file). Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). This is one complete honest slice: **read**. Everything that changes a cluster is a later slice (F-SDK-1121).

## What the old tile does (read before the slice was chosen)

Three columns (clusters with the switcher, namespaces with pod counts and a filter, kinds), the table of objects with sortable columns that drop when narrow, a side panel for the selected object (Summary, YAML, Events, Related, Logs, Instances), Allow changes per cluster and the actions (restart, scale, delete pod, cordon, uncordon, delete, apply a YAML file), port-forwards, an exec terminal, a secret reveal, Launch cloud mode, and the cluster list shared with Settings and the AI IDE. The feed (`ExpFeed`) keeps the list and the namespaces fresh on one thread; the detail jobs run on threads of their own; a failing refresh keeps the last list on screen.

## What was built

| Piece | Where |
|---|---|
| The app `K8sApp: UiApp`: Browse (three buttons for cluster, namespace and kind, Filter, Refresh, Start; the table), a picker page for each choice (a `ListView` with search), the Object page (tabs Summary, YAML, Events, Logs; log controls Container, Previous, Tail) | `crates/iyakki-app-k8s/src/lib.rs` |
| The port `K8sPort`, the plain data it speaks (`ClusterRow`, `ResTable`, `Detail`, `Load`...), the in-memory cluster `MemK8s` | `crates/iyakki-ui-sdk/src/k8s.rs` |
| The shell's port `CoreK8sPort` over the registry, the managed k3s's `Rig`, the feed and one thread per object; the tile `K8sSdkTile`; the person's choice `k8s` (25th id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/k8s_sdk.rs`, `sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app k8s` | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The app depends on `iyakki-ui-sdk` only. The SDK did **not** take a dependency on the model crates: the port speaks its own small plain types and the shell port converts from `iyakki-k8s-model` (the feed's `Listing` and `NsList`, `kx::summary`, `kx::object_yaml`, `kx::fetch_logs`). That keeps `iyakki-ui-sdk`'s "no machine access" list as it was and the in-memory port free of the cluster engine. The SDK change is additive (a new module `k8s`, not behind the `uikit` feature, one line in `lib.rs`).

## Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| Pages, one pane at a time (Browse, a picker for each of cluster, namespace and kind, Object) instead of three columns and a side panel. | Works at 360 wide and at text 3x; no split-pane widget in the SDK. | Decided. |
| Read-only: no Allow changes, no restart, scale, delete, cordon, apply; no port-forwards, exec, Related, Instances, reveal, Launch cloud mode, no cluster switcher page. | Slice. Rows F-SDK-1121 (changes), F-SDK-1122 (the rest). | Yes. |
| A tap on a table row opens the object at once (the SDK table activates on a tap); the old tile selected the row and showed the panel beside it. | One pane at a time. | Decided. |
| No status colour on a pod's row (CrashLoopBackOff, Pending ...); the status is text in the Status column. The port carries `Health` already. | The SDK `Table` has no cell or row colour. | Yes (SDK gap). |
| The YAML and the logs are cut at the pane's width, not wrapped, and have no folding, search or Wrap switch; the log has no Follow or Pause switch, it is read again every 2 s unless "Previous" is on, and starts at the newest line. | No YAML viewer or log viewer widget in the SDK; a `ScrollArea` of mono lines. | Yes (SDK gap, F-SDK-1122). |
| Choosing a cluster is kept per person like before (`k8s-tile-<user>.json`, namespace and kind per cluster) but is not written to the cluster registry as the active cluster (the old `remember_in_registry`), so the AI IDE and Settings do not follow it. It is audited as `k8s.cluster`. | `remember_in_registry` is private to the tile. | Yes (F-SDK-1122). |
| The first screen of a pod's logs asks `kubectl logs --tail=N` again every 2 s; the old tile asked only for what came after the last timestamp and merged. | Simpler; the tail is at most 2000 lines. | Cosmetic. |
| A stopped, not set up or failed managed cluster says so in a sentence and offers Start; the old tile showed a card with Start and the reason. | Same facts, drawn as text and a button. | Closed. |

## Tests

* `iyakki-app-k8s` (Mac, in-memory cluster): 22 lib tests (cluster, namespace and kind choices and what the port is asked, filter and Esc order, sort, an object's four tabs, secret masking, the log controls, logs for pods only, a cluster that cannot be asked and recovers, a loading object, the heartbeat and the picker, id/title/hint/help, every control named, inside the pane and 44 high on touch at three sizes, text 1x and 3x, on nine screens; source rules; goldens at three sizes and Material light and dark; two scroll tests with the shared harness (the table, the YAML with keys); the log starts at the newest line) and 1 touch test (five sizes, text 1x and 3x).
* The SDK module `k8s` is exercised by the app tests; `iyakki-ui-sdk` lib tests (765) pass; the docs test needs `python3 dist/sdk/gen-widget-docs.py` (done).
* The shell port and tile (`k8s_sdk_tests.rs`, over a fake `kubectl` with canned JSON): the clusters, the kinds, the table of all namespaces and of one, namespace column dropped, the view kept per cluster, the namespace list with pod counts; a stopped cluster; an object's summary, YAML, events and logs without blocking; a secret never leaves with its values; the tile's name and colour; the choice opens the SDK version only when chosen.
* **Not run:** a real cluster, a device, a browser; the old tile's own tests (cluster client, the feed's retries, the switcher, the changes) are not ported because the slice does not do those things; a parity test with the old tile; a WASM tile.

## Chat tools

None in this slice (F-SDK-1123). The model has `k8s_custom_resources` and `k8s_apply_yaml`; the old tile has no tool for its choices either, against the rule that every switch has a tool.

## What took longest

1. Choosing the line between the port and the model: the old tile's state (`Rig`, `Kube`, `ExpFeed`, `Prefs`) is entangled with drawing; the port took the data out and left the entanglement in the shell file.
2. Remembering that a `Table` tap activates a row (a first draft of a test expected a first tap to only choose it), and that the table's header buttons are named `Sort by <column>`.
3. A mutable borrow of the canvas inside `c.text(.., &fit(c, ..))` (a pitfall listed in the template).
4. The shared scratchpad: another lane overwrote a helper script of the same name; scripts are now named per lane.

## Changes and chat tools (lane A, 2026-11-29): rows F-SDK-1121, F-SDK-1500, F-SDK-1123

What was left by the read-only slice and is now written: the changes of the usual screen, and a chat tool for every switch.

| Piece | Where |
|---|---|
| The port's second half: `Change` (restart, scale, delete pod, cordon, uncordon, delete, apply a file), `ChangeCard` (what the question says), `Allow`, `RunState`; five trait methods `allow`, `set_allow`, `plan_change`, `run_change`, `run_state`, each with a default that refuses in words (additive: another port stays read-only). `MemK8s` plays them and records every ask. | `crates/iyakki-ui-sdk/src/k8s.rs` |
| The app: key `a` or the object page's button turns Allow changes on or off for the chosen cluster; with it on the object page offers the changes that fit the kind (keys e, s, d, c, u) and the table page offers Apply YAML (key y). Every change opens a Material dialog (`Dialog::ask`, or a `ModalForm` for a typed name, a number of replicas or a file path); a wrong name or number keeps the dialog open with the reason; only the yes sends; the result or the failure shows on the status line; a deleted object leaves the page. | `crates/iyakki-app-k8s/src/lib.rs` |
| The shell port over the model's own `Action`: validation, the card's words, the typed-name rule, `run_action_reported` on a thread (the rollout reaches the ledger of waiting work), an audit line before the run (names only, never a manifest's text), the switch kept per cluster in the person's prefs file like the usual screen, administrators only, never a cluster that looks like production. An apply reads its file through the core's files and is dry-run first by the model. | `crates/iyakki-apps/src/apps/k8s_sdk.rs` |
| Chat tools: `k8s_clusters`, `k8s_list`, `k8s_get` (summary, yaml, events, logs; free; marked untrusted; a secret's values masked), `k8s_change` (asks every time, never granted, Auto mode never approves it; its card says what happens and on which cluster); `k8s_apply_yaml` stays as it was. | `crates/iyakki-agent/src/k8schat.rs`, `k8sexptools.rs`, `iyakki-shared/src/toolpolicy.rs` |

Differences from the old tile (new): the table page shows the Allow button only while it is on (KI-1700); the card is a dialog, not the panel at the side; no output panel while a change runs, only the status line (the lines are kept in `RunState` for a later view); a scale's number and a delete's name are typed in the dialog's form. Chat: KI-1702 (the screen's switch is not read by the tool).

Tests: `iyakki-app-k8s` 39 lib tests (17 new in `changes_tests.rs`: the switch per cluster, administrator only, no key asks anything while off, the buttons per kind, a restart's question and its yes, a typed name for a delete and a wrong one, a pod delete leaving the page, a stray Enter on a dangerous card, a scale's number and a bad number, cordon and uncordon, an apply by path then the list of objects, a failure and a slow change, keys swallowed under a question, every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x with the cards open, a long card scrolling by wheel, Material skins) and the touch test, with new goldens (allowed, changes, ask at three sizes; ask on Material light and dark). Shell port: six tests over a fake `kubectl`. Agent: seven tests on the chat tools over a fake cluster. Not run: a real cluster, a device, a browser, the WASM tile, a parity test with the old tile.

## Port-forwards, the shell, Related, Instances and reveal (lane C1, 2026-11-29): rows F-SDK-1122, F-SDK-2102 (split: F-SDK-2100, F-SDK-2101)

What was built. SDK port (`iyakki_ui_sdk::k8s`, additive, every method refuses in words by default): `forwards`, `start_forward`, `stop_forward`, `terminal`, `pod_session`, `reveal`, `hide`; `Tab` gained `Related` and `Instances`, `Detail` gained `related`, `instances` and `revealed`; `parse_forward` reads `svc/web 80`, `pod/web-1 18080:8080`, `deploy/api 3000 18080`. App (`crates/iyakki-app-k8s`): the Forwards page (a list, a form for the words, a card, a question before Stop), the pod shell as a page that embeds `TerminalView` (action base 400000) and asks the host's terminal port for a session in the pod, the Related tab as a list whose row opens the object and moves the table to its kind and namespace, the Instances tab as lines, the reveal question and the hide. Shell port (`k8s_sdk.rs`): forwards through the old tile's `CxPort::start_forward` (the core's facet, whose own card for `k8s.portforward` is asked there; administrators only; a vault kubeconfig refused in words) with the `k8s.port_forward` and `k8s.port_forward_stop` audit lines; the terminal is `CoreTerminalPort::for_app(core, user, "k8s")`; related and instances are the model's `related` and `list_instances` on one thread each; reveal audits `k8s.secret.reveal` by name before the values are fetched without the mask and `hide` fetches them masked again.

Differences from the old tile. The Forwards button of the table page shows only while a forward runs or Allow changes is on (KI-1983); the Shell, Forward and Show-values buttons are on the Summary tab; Related is a list (the old tile drew lines and opened the row by a key); the shell is a page of its own over `TerminalView`, not a hand-over to the CLI tile; a forward needs a namespace and says so in the form.

Decisions taken (owner delegated, 2026-11-21): the shell goes through `TerminalView` (the row asked the owner); a secret's values never go into a tool answer (the tool shows them on the screen); the reveal question is the dangerous kind (Cancel is the default).

Tests: `iyakki-app-k8s` 67 lib tests (28 new in `more_tests.rs` and `chat_tests.rs`) and 2 touch tests, `k8s_sdk` 16 shell tests (6 new), all on Macs. Not run: a real cluster, a device, a browser. Not written: Launch cloud mode, the cluster page and the registry hand-over (F-SDK-2100); colours by health, wrapped YAML, a WASM tile, a parity test (F-SDK-2101).
