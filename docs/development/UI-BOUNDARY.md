# The UI boundary: `iyakki-ui` and the core (alpha.4 item 0, stages c to e)

Status: design plus the build side, 2026-11-15. Branch `alpha.4/ui-boundary`. Owner condition for cutting alpha.4: the split is done, the build is
layered, an SDK for UI exists. This page says what is built, what is only drawn here, and the smallest honest next cut. Related:
ALPHA-4-PLAN.md item 0, [FAST-LOOP.md](FAST-LOOP.md), [LAYERED-ROOT-DESIGN.md](LAYERED-ROOT-DESIGN.md),
[COMPONENT-UPDATES-PLAN.md](COMPONENT-UPDATES-PLAN.md), [UI-OS-SPLIT-PLAN.md](UI-OS-SPLIT-PLAN.md), [CORE-CONTRACT.md](CORE-CONTRACT.md), [BOUNDARY.md](../../BOUNDARY.md).

## 1. Where things are today (measured by reading the code)

* One program, `/usr/bin/iyakki`, is PID 1. `start_shell_thread()` in `crates/iyakki-core/src/main.rs` runs the shell (and with it every app) as a **thread**
  of that program, kept alive by `keepalive::run_kept`. The shell and the agent share one in-memory `ShellEnv` / `Services` (`shell_env_with`, `SHARED_ENV`).
* `iyakki-apps` (stage a, done) holds the apps; the shell depends on it. It calls `iyakki_agent::` 3,589 times in 354 files: the apps use the agent's
  services directly, in the same address space. Only the migrated tiles (`tests/data/migrated_tiles.list`, `iyakki-tile-*` crates) go through a port trait.
* The layered pack has three layers (`dist/buildroot/layers.txt`): `base` (`provides base_abi=1`), `core` (`provides core_iface=1`, needs `base_abi 1..1`),
  `ui` (needs `core_iface 1..1`, `base_abi 1..1`). Today the `ui` layer holds fonts, icons, samples, theme and the web-view helper only. The program is in `core`,
  so **an apps change changes the `core` layer** (a rebuilt program is about 38 MB; LAYERED-ROOT-DESIGN.md) and the `ui` layer does not move.

## 2. What runs where, after the split

| Program | Layer | Holds | Does not hold |
|---|---|---|---|
| `iyakki` (core, PID 1) | `core` | boot, services, the agent, vault, approvals, the broker, device access, the developer-mode server, the core API server | the shell, any app, any drawing code |
| `iyakki-ui` | `ui` (`usr/bin/iyakki-ui`, `usr/libexec/iyakki-ui/**`) | the shell, the apps, the tile host, uikit, the in-house web engine's drawing side | `/proc`, `/sys`, `/dev` readers, process spawning, key material, direct service state |

`iyakki-ui` is started and supervised by the core (the way the shell thread is today, with the same crash policy: restart on the same session, rebuild after
repeated crashes). A restart of `iyakki-ui` does not restart the machine, the services or a running flow. The core stays up when the UI is replaced: that
is what makes `push-apps` seconds instead of a reboot.

## 3. The API surface the UI is allowed to use

Everything goes through the core (owner rule 2026-11-14): the UI asks, the core checks capabilities and approvals, logs, then acts.

| Surface | Number | Where | Rule |
|---|---|---|---|
| Layer interface core to UI | `core_iface` = 1 (in `layers.txt`, `provides` of `core`, `requires` of `ui` as `1..1`) | the layer manifest, checked by the first stage and by the update code before anything is written | raise it only when the UI-visible surface breaks; the UI layer then ships with the core layer |
| Libraries and ABI under both | `base_abi` = 1 | the same | a base library change that breaks a program |
| Typed core API | contract 0.2 (`CONTRACT_VERSION`, `crates/iyakki-core-api/src/contract/hello.rs`; minors only add; `OLDEST_MINOR` 1) | `iyakki-core-api`, `hello` and `negotiate` first | domains, calls, events, streams; transports `in_process` today, `dev_mode` and `relay` later, `local_socket` for `iyakki-ui` |
| Tile ABI | `iyakki-tile-abi` / `iyakki-tile-api` | tile apps, the SDK | a tile sees only `iyakki-uikit` plus the tile API |

The UI never sees `Services`. What it sees is the contract's domains (settings, vault, flows, consent, devices, audio, sysinfo, router, bundle, wizard ...) as
typed calls and event streams. The transport for the process boundary is the same contract over a Unix socket in `/run/iyakki/` owned by the core, with the
caller identity set by the core (the socket's peer credentials), never by the UI: a UI cannot make itself look like another caller.

## 4. What tests enforce today (and what they do not)

| Test | What it holds | State |
|---|---|---|
| `iyakki-core/tests/boundary.rs` (+ `BOUNDARY.md`) | process spawns and system-level libc calls only in listed files | green, applies to every crate |
| `iyakki-core/tests/dependency_ratchet.rs` | apps do not read `/proc`, `/sys`, `/dev` or use the hardware crates; list `shell_kernel_access.allow`: 5 uses in 3 files; tile crates depend on `iyakki-uikit` only (1 listed exception); migrated tiles may not name `Services` | green, only shrinks |
| `iyakki-core/tests/kernel_single_reader.rs` | one reader per kernel fact; 80 listed (path, file) pairs | green, only shrinks |
| `test-affected.py` + `crate-layers.txt` | which crates a change can break, by layer | green |
| NOT enforced yet | that `iyakki-apps` / `iyakki-shell` do not call `iyakki_agent::` (3,589 call sites); that no app links `iyakki-agent` | needs a ratchet over `iyakki_agent::` uses, shrinking per slice |

## 5. The smallest honest first cut

The process split cannot be done by moving a `main`: 354 files call the agent in-process and the shell shares one `Services` with the core. Options considered:

1. **`iyakki-ui` links the agent and builds its own `Services`.** Quick to compile, wrong: two owners of the settings file, the vault, the approval queue and the device
   handles. Rejected.
2. **Move the 3,589 call sites to the contract first, per slice, then cut the process.** Right, slow. Each slice (a domain: Settings, Store, Browser, IDE, Chat) ends green
   by itself and ratchets the `iyakki_agent::` count in the apps down. This is the CORE-ACCESS-MODEL slice list, now with a number to watch.
3. **Cut at the tile boundary first:** tiles that already speak only `tile-api` (the migrated list and the `iyakki-tile-*` crates) run in `iyakki-ui`; the rest of the
   apps stay in the core's shell thread until their domain is migrated. Needs the drawing path between the processes (display-list mode, CLIENT-SPLIT-DESIGN.md).

The cut of this round is therefore on the **build and deploy side** only (what the owner's goal is about), and the process split is staged as 2 then 3:

* Done now: layer rules reserve the `ui` layer for `usr/bin/iyakki-ui` and `usr/libexec/iyakki-ui/**` (a test builds two roots that differ only there and shows that only
  the `ui` layer changes; section 6); `iyakki dev push-apps` ships one program file as a binary delta and tells the truth about the restart.
* Not done: a program called `iyakki-ui`, the `local_socket` transport, the `iyakki_agent::` ratchet, a restart of the UI without the device.
* Until `iyakki-ui` exists, an apps change still produces a changed `core` layer (the one program), and applying it needs the device to restart. `push-apps` makes that
  path as short as it can be (delta of a few MB instead of the program, no image build, no layers rebuild) and says so in its output.

## 6. Build side

* `dist/buildroot/layers.txt`: two rules put `usr/bin/iyakki-ui` and `usr/libexec/iyakki-ui/**` in `ui`, before the `core` rules (first match wins).
* `dist/buildroot/test-ui-layer.sh`: splits two tiny roots with `layers.py` that differ only in `usr/bin/iyakki-ui`: the `ui` layer file name (its hash) changes, `base` and
  `core` are byte-identical; and a root that differs only in `usr/bin/iyakki` changes only `core`. Runs without Buildroot, QEMU or a device (needs `mksquashfs`).
* Pack: `iyakki dev update-pack --against PREV` already carries only the layers whose hash changed (`pack_layers.rs`); `quick-push.sh --layers --against` passes it. With
  the `ui` rule an apps-only change gives a pack of one layer. The signed full-pack path is not touched.
* `iyakki dev push-apps`: below.

## 7. `iyakki dev push-apps`

```
iyakki dev push-apps --bin FILE [--target /usr/bin/iyakki] [--against OLDFILE] [--shell]
```

Makes a hot-patch pack with one file (`FILE` at `--target`), as a binary delta against the program that was pushed last (kept in the developer home under `push-apps/`; the
first push, or `--against`, decides), sends it with the existing patch route, and applies it for the next start. It asks nothing of the PC's own: **the device shows the approval
card and the person at the device answers it** (the PC only waits, as for every other `dev` command). It never reboots. When the target is the core program it says that
the device must restart for the new program (the shell is a thread of it); when the target is `/usr/bin/iyakki-ui` (after the process split) it applies live and the core restarts the UI.
Measured numbers: [FAST-LOOP.md](FAST-LOOP.md), "Deploy path".

**Since 2026-11-27 (hot push):** on a device with live restart on (`iyakki dev patch live-enable`) the same command applies without a device restart: a push of the core program asks the core, which is root, for
the in-place restart (the request is the core's own, through the API route `POST /v1/dev/patch/live`, scope `update` and the patch card; no computer is granted root), and a push of `/usr/bin/iyakki-ui` only
restarts the UI program under the supervisor. A repeat push replaces the earlier program under the one id. The full design and the order to follow: [LIVE-RESTART.md](LIVE-RESTART.md), "Hot push".

## 8. The SDK for UI

What exists: `iyakki-tile-abi` / `iyakki-tile-api` / `iyakki-tile-kit`, `iyakki-sdk-emulator` (a window that emulates the device), `iyakki dev push DIR --watch` for tile apps
(live reload, no image). What the owner's condition needs on top, in this order: (1) the contract client crate for a UI written outside the repository (`iyakki-core-api` plus a
transport), (2) a sample UI program that uses only that client and runs against `iyakki-core-fake`, (3) the `iyakki-ui` skeleton the core supervises. (1) and (2) are separate rows
in FEATURES.md and are not built.

## 9. The ratchet and the first slice (alpha.5, branch `alpha.5/ui-program`)

**Measured, non-test code only** (test files, `#[cfg(test)]` modules and comments left out; one use is one `iyakki_agent::path` or one item of a `{...}` group). The 3,589 above
counted tests and every line; the figure to watch is now **2,436 direct uses before the first slice, 2,433 after it** in `iyakki-apps` and `iyakki-shell` (the full table by domain, agent module and file is
[UI-AGENT-USES.txt](UI-AGENT-USES.txt), regenerated by `IYAKKI_UI_USES_WRITE=1 cargo test -p iyakki-core --test ui_agent_uses`). The test
`crates/iyakki-core/tests/ui_agent_uses.rs` fails when a domain or an agent module grows, when a module that is not listed appears, or when the numbers are lower than the allow list
[ui-agent-uses.allow](ui-agent-uses.allow) says (lower it then, so it cannot grow back).

**First slice done: the mixer** (`iyakki_agent::mixer`, 4 uses, now 0). The contract is `iyakki_core_api::Core` (`crates/iyakki-core-api/src/uicore.rs`) with the facet
`Core::mixer()`: `stats()`, `active_sources()`, `play_wav()`. The apps and the shell hold it as `cx.core` / `Shell::core`. Real implementation
`iyakki_agent::corehandle::AgentCore` (built once in `Shell::new`, the composition root; this is the one new direct use, counted under `other`), fake `iyakki_core_fake::FakeCore`.
The Settings Sound page, the volume bar's list of sounds and the check-up tone no longer name the agent's mixer. Existing tests run on the real handle (unchanged
behaviour); a new test drives the Sound page from the fake.

**What is next** (domain by domain, smallest contract first): the rest of `sound` (`audioout` settings types and `syssounds` cues, 54 uses; needs the sound settings as contract types), `input`
(22), `display` (95), then `cluster`, `files`, `store`, `settings`, `chat`; the large `other` group (about 850) needs sorting into domains first. After every domain has a contract
facet, the process cut over a local socket (stage 2/3 above). Nothing here starts a separate process yet.

## 10. The real core serves the transport (F-SPLIT-07, alpha.5, branch `alpha.5/q-followups`)

`iyakki_agent::contract_local::uiserve` serves the line transport of `iyakki-ui-client` from the REAL core (the adapters of `Core`: settings, vault, flows of one
account, the real catalog `hello`), to a UI program on the same machine over a **unix socket** (`/run/iyakki/ui/ui.sock`, folder 0700, socket 0600; no TCP port). It is
**off by default**: the switch and the grants are the file `ui-socket.json` in the data folder, changed only by an administrator through the chat tools `ui_socket_status` (free) and
`ui_socket_set` (asks every time; switching on is a hard ask that Auto mode never approves). The core's start-up (`start_devmode_watch`) runs `uiserve::watch`, which follows the file
every two seconds: on starts the listener, off or a changed grant closes it and removes the socket file.

The caller is the LISTENER's, never the request's: `CallContext::remote(account, Transport::LocalSocket, scopes)` (a new transport value, never local), so a local-only call
(`vault.unlock`, the answer to a consent question) is refused like for any remote caller and is not on the transport at all. The grantable scopes are those of developer mode minus
`consent:read`. The audit lines are the adapters' own ("account via uisocket: call [risk] outcome", no values). `iyakki_ui_client::server::serve_unix` and
`client::Connection::unix` are the two ends.

Not done (still F-SPLIT-07): the supervised `iyakki-ui` program (F-SPLIT-03 is the ratchet on the way there), pushed events (a connection gets `settings.watch` and `flows.events` as
calls, not as unsolicited lines), binary chunks (`streams` over this transport), a pairing step for the socket (the file mode is the only door today), and a Settings page switch
(the chat tools are the only way to turn it on).

## 11. The scripted split (alpha.5, lane q-split-core)

The `iyakki_agent::` ratchet is worked down by scripts under `dist/split/` instead of by hand:

* `dist/split/move_types.py MODULE...` (pass 1): for each flat agent module it finds the top-level `struct`, `enum`, `const`, `type` items and their `impl`
  blocks, keeps the ones the UI names plus what they need (a fixpoint: nothing may use a `crate::` path outside `iyakki-shared`, call a function of the
  file, or use an agent-only type), moves them into `crates/iyakki-shared/src/MODULE.rs` (fields and inherent methods become `pub`), leaves
  `pub use iyakki_shared::MODULE::{...};` in the agent so nothing else changes, and rewrites the UI paths. `--dry` shows the plan, `--undo` takes a module back.
* `dist/split/pass1.py MODULE...` runs it, compiles `iyakki-shared`, and for each error blames the moved item that holds the line: it goes into
  `dist/split/excluded.txt` (it stays in the agent) and its module is moved again without it, until the crate compiles. Set `RCARGO` to the cargo front end
  (`RCARGO="path/to/rcargo $PWD"`). Then `cargo check --workspace --tests`, regenerate `UI-AGENT-USES.txt` and lower `ui-agent-uses.allow`.
* Result of the first run: 500 items of 120+ modules, 1,972 -> 1,596 uses. What is left (about 880 function and method uses, 490 uses of stateful
  types such as `Tools`, `Services`, `Runner`, `History`, `Ledger`) needs facets or a facade (pass 2): the functions cannot move, the UI has to ask the core.

## 12. Sound and cameras (alpha.5, lane q-split-sound-cam)

Two more `Core` facets, written by hand (`iyakki-core-api::soundctl`): `Core::sound()` (`SoundControl`: the output selector's state, the person's sound settings, the
notices of the output watcher, the outputs found under a `/proc` tree, the card that starts slowly) and `Core::cues()` (`CuePlayer`: the sign-in, sign-out, notification
and job-done sounds). Reading only: a change of the volume or the output still goes through the settings. Real adapter `AgentCore`, fakes `FakeSound` and `FakeCues`
(`iyakki-core-fake::sound`), both with a "no sound" default so a core without sound answers quietly. The data types they speak (`SoundSettings`, `Output`, `Choice`,
`choose`, `Cue`, `Outcome`, `CueHandle`, `CueOut`, `Master`) live in `iyakki-core-api::soundtypes`; `iyakki_shared::audioout` and the agent's `audioout` and `syssounds`
re-export them, so the old paths still work. The Devices popover (`Probe::core`), the Sound and Keyboard pages, the volume keys, the top bar and the shell's cues use the
facets; a test that builds a made-up `/proc/asound` gives its fake core a scanner (`FakeSound::set_scanner`).

Cameras: the CAMERAS tile's source (the hub, the recorder and the motion watcher for one person) is now `iyakki_agent::camsource::HubSource` (it was `ShellCameras` in
the app), and the red sign's names, the click that stops it and the person-to-hub rights are in the same module. What is still in the app: building the hub (this
computer's USB cameras, the picture encoder, the audit sink), `clientmedia` and the assistant's camera tools.

## 13. Bucket b0 of the module split (alpha.5, branch `alpha.5/q-split-b0`)

Twenty modules with four or more UI uses were cleared or cut down by hand, with no seam file (a module that only re-exports the agent for the UI does not count as cleared):

* **Moved to `iyakki-shared`, the old path re-exported by the agent:** `providers` (`Kind`, `ProviderCfg`, the name checks), `target` (`Target`, `ChangePlan`, read and write of the project's target), `gpu` (the whole detection, report and test-prompt parser; only `save_last_test` stays), `quiet` (`Env`, `ASOUND`), `tzdetect` (`apply`, `due`), `pkg` (`parse`, `Review`, `Package`, `Manifest`, the signature checks), `fwpack` and `fwextra` (the licence, outcome and plan logic; only the download and the real environment stay), `media` (`MediaStore`, the folder scan and the queue state), `mcp` (`McpClient`, the config file), `inputprofile` (all of it), `checkup` (all steps; only `Inventory::read`, now `read_inventory`, the tone and `start_mic` stay), `quickinstall` (`Item`, `Group`, `Latest`, `Facts`, `order`, `resources`, `ollama_cluster` choices, the uninstall plan), `idebrowser::OpenRequest`, `ocipush::RegistryHttp`.
* **Facets of `iyakki-agent-api::facets_b0`** (`cx.agent.b0()` for calls that need only their arguments, `cx.services.b0()` for calls over the person's services; real implementation `iyakki-agent/src/facets_b0.rs`, fakes are the trait defaults and `NoB0`): `providers` (thinking sink), `quiet` (the system environment), `target` (plan and apply a change), `idebrowser`, `ocipush` (the registry connection), `linuxapps` (the workspace sandbox), `media` (the shared player as `MediaPlay`), `gemini` (the live voice settings), `mcp`, `checkup`, `quickinstall` (jobs, presence, start, upgrades, facts, uninstall, firmware and test jobs, ollama host), `sharedfolder` (the tools and the restore), `disksformattools` (the tools).
* **Still counted here:** `gitkeys` (`GitKeys` needs `sshkey` and the vault), `disksformattools` (`Req`, `to_op`: `disks` types), `linuxapps` (`LinuxApps`), `gemini` (the settings page), `sharedfolder::Shares`, `checkup::start_mic`, `quickinstall::{ide_git offer, platform_services}`.

## 14. The UI as its own program (F-SPLIT-03, alpha.7, branch `alpha.7/impl-split`)

Decision: the door is a **unix domain socket**, not D-Bus (no bus daemon to ship, the kernel names the peer, a descriptor can travel with a line).

* `crates/iyakki-ui-bin` is the program `iyakki-ui` (`--socket PATH` or `--in-process`). `--in-process` (feature `in-process`) runs the shell with the real services linked in, as `iyakki shell` does: the build and test option for the QEMU and desktop window. `--socket` connects, negotiates the contract and reports; the shell's services are NOT yet served over the socket (the shell still needs a `ServicesHandle` with hundreds of methods), so it ends with status 3 and says so.
* `iyakki_ui_client::ipc`: `peer_of` reads `SO_PEERCRED`, `peer_allowed` lets root and the one UI user in (`server::serve_unix_for` closes any other peer), `make_bulk` / `send_with_fd` / `recv_with_fd` / `read_bulk` hand a block over as a sealed memory file (`memfd_create`, `SCM_RIGHTS`, at most 64 MB) so display lists, audio blocks and camera frames do not travel through the line transport.
* `iyakki_core::uiprocess`: when `/usr/bin/iyakki-ui` exists and `iyakki.ui=process` or `/etc/iyakki/ui-process.enabled` asks for it (alpha.11: it is the DEFAULT whenever the program is in the image, `iyakki.ui=thread` is the way back, the flag file is gone: section 17) (the kernel parameter `iyakki.ui=thread` forces the old way), `main` starts it under the helper supervisor (restart with a growing pause, give up after six quick crashes, then the shell runs as a thread of the core so the person is never left without a screen). Off by default. The restart passes `--restore`; the shell's own sealed token still decides whether anything is restored (developer mode only, F-SHELL-65).
* The layered image: `post-build.sh` installs `IYAKKI_UI_BIN` as `/usr/bin/iyakki-ui` when a build made one; `dist/buildroot/layers.txt` already puts it in the ui layer.
* Benchmark: `crates/iyakki-ui-client/tests/bench.rs` (run with `--nocapture`, or `IYAKKI_BENCH_OUT=file`): 2,000 `settings.get` round trips over a real unix socket, and a 32 MB block handed over as a memory file against the same bytes through a plain stream. It asserts correctness only, no time limit. First numbers (Linux build host, 2026-11-18): round trip p50 17 us, p99 24 us; 32 MB block 26 ms by memory file (including making the sealed file and reading it back) and 15 ms by stream copy.

Not done: the shell's services over the contract (so the program can run the shell without the agent linked in and the ui layer shrinks to a few MB), the pushed events and binary stream calls on the transport, a QEMU boot with `iyakki.ui=process`.

`bulk.get` (alpha.7): `iyakki_ui_client::server::serve_unix_bulk` answers it with a `BulkSource`; the block arrives as a sealed memory file passed beside the answer line (`Connection::bulk_get`). The real core serves it (alpha.7, impl-S1): `uiserve::CoreBulk` is the `BulkSource` of its socket, with the block `settings.all` (every setting the listener's scopes may read, through the same adapter as `settings.get`) and an extra source in `Facets::bulk` for a producer to come; a display-list or frame producer is not there (F-SDK-29, which waits for an owner decision on the display-list protocol). The same listener now closes a peer that is neither root nor the socket's owner (`SO_PEERCRED`), and `settings.subscribe` pushes `{"push":"settings","events":[..],"gap":bool}` lines (the point to continue from is taken before the answer, so no change is missed; the machine side looks every 30 ms, the client does not).

Pushed flows and app events (alpha.7, lane implW1, D-SPLIT-07-PUSH): `flows.subscribe` and `appevents.subscribe` start the same kind of push as `settings.subscribe`: `{"push":"flows","events":[..],"gap":bool}` and `{"push":"appevents",...}` lines, through the same guarded read the client could call itself (`flows.events` needs `flows:read`, `appevents.events` needs `events:read`; the starting point is taken before the answer). One subscription per kind per connection, counted in the same limit of 4. Additive: the catalog does not change; `hello` lists `subscribe` for `settings`, `flows` and `appevents` only where the core serves them. Reading app events hands them out, so a subscribed connection is their reader: a second reader of the same person's feed would miss what the push took.

## 14b. `iyakki-ui --socket` runs the whole shell (F-SPLIT-03, F-SPLIT-07, alpha.7 final, group Y3)

`cargo build -p iyakki-ui-bin --features socket-shell` is the program of the ui layer: the launcher and every app, with no agent, no core and no composition root in its dependency tree (`tests/no_agent.rs` checks it; `iyakki-core-local`, the machine facts the UI reads itself, is the one crate of that list that comes with the shell). `socket_shell::environment` connects (waiting for the core's socket for a while, because the core opens it as it starts), checks that the core serves the object calls, and installs what `iyakki_compose::wire()` installs for the in-process program, built from the socket: `RemoteServicesHandle` for the shell's services, `UsersSrc` over the served `AccountsApi` for the accounts, the `AuditApi` root for the audit log, `RemoteAgentApi` for the process-wide agent facade (the three traits the core serves are remote objects, every other trait answers its own quiet default), `SocketCore` for the core handle (settings, vault status, flows, assistant, cameras, and the file scope asked of the core with `ServicesFileScope`), `UiHost` for the host (it names the machine and cannot power it off), and the core's chat runs (`install_chat_runs`: the chat sends a `RunRequest` as data and reads the events of the core's own run through `core_run::remote_run`; the tool chain, the approval rules and the budget are the core's).

(Out of date since alpha.8: all six tiles are served and open with their real screens, section 17.) What the program does not get, and says so: FLOWS, TALES, LAB, STORE, RADIO and MEDIA need a live object of the core that no quiet answer can stand in for, so the tile opens as `UnservedApp` ("not available in this UI program yet", D-SPLIT-03-UNSERVED); the rest of the services the core does not serve answer their quiet value (D-SPLIT-03-QUIET). The program ends with status 5 when the core stops answering (`CoreWatch`: five misses in a row, two seconds apart) and the supervisor starts it again.

Supervision: `uiprocess::mode` decides (kernel parameter or flag file), `uiserve::hand_over` switches the UI socket on for the program with `PROGRAM_SCOPES` and the objects before it is started (D-SPLIT-03-SOCKET), the supervisor restarts it with a growing pause and gives up after six quick crashes (then the shell runs as a thread of the core), and a program of the first-party kind is told a pace of `FIRST_PARTY_RATE` instead of the catalog's 120 calls a minute (D-SPLIT-07-RATE). Blocks: `bulk.get` also serves `display.<name>` (the display list of an SDK app the core runs, `Host::record`) and `camera.<view>.<camera>` (the newest JPEG of a view the person agreed to), see `iyakki-compose::frames` and D-SPLIT-07-FRAMES.

Proof: `crates/iyakki-ui-bin/tests/socket_shell_fake.rs` (a reference server with one host of remote objects over a throwaway device) and `socket_shell_real.rs` (the real core's `uiserve`): the login screen draws, a wrong password is refused by the core's accounts, the person signs in, the launcher draws, thirty apps open and draw, a setting changed on the Cloud mode page of Settings lands in the core's own settings and its audit line is in the core's log, a chat message becomes a run of the core and its answer is on the screen. Not run on a booted device (Manual).

## 15. The assistant and the camera views over the socket (F-SDK-85, F-SDK-166, alpha.7, branch `alpha.7/impl-sdk-c`)

`iyakki-ui-client/src/facets.rs` carries two more domains on the same line transport: `assistant.*` (`models`, `roles`, `open {app, spec}`, `set_context`, `choose`, `send`, `poll`, `subscribe`, `decide`, `answer`, `cancel`, `history`, `close`) and `cameras.*` (`list`, `open {app, spec}`, `decide`, `state`, `set_visible`, `frame`, `overlay`, `snapshot`, `ptz`, `events`, `close`). `SocketCore::assistant()` and `SocketCore::cameras()` give a UI program the same traits the shell has. The person is the listener's (`Served::ctx`), never the request's; a connection reaches only the sessions and views it opened, and the views and sessions of a connection are closed when it ends.

* **Scopes** (granted with `ui_socket_set`, listed by `ui_socket_status`): `assistant:use`, `assistant:approve`, `cameras:view`, `cameras:consent`. The `approve` and `consent` scopes are what let a connection say yes to a tool card, a camera consent, a snapshot or a move; a no needs none. They are scopes of this socket only (`uiserve::FACET_SCOPES`), not of the paired-computer contract. The FLOWS objects add `flows:edit` (change flows, the assistant's book, the message policy) and `flows:hooks` (webhooks and "allow this program": the asks), beside the contract's `flows:read` and `flows:run`; the program's default scopes (`PROGRAM_SCOPES`) hold `flows:read`, `flows:run` and `flows:edit`, not `flows:hooks` (D-S5-02). Every call of the six objects names its scope, and the person is always the account the core knows.
* **Events are pushed.** After `assistant.subscribe {session}` the machine writes `{"push":"assistant","session":..,"events":[..]}` lines between answers, from a thread of the connection (so it ends with it); at most 4 subscriptions per connection. `SocketAssistant::wait_events` blocks until some arrive; `poll` hands out what already arrived. The core's own facet is pull-only, so the machine side looks every 30 ms; the UI does not.
* **Pictures** are cut into 40 KB chunks (a line is 64 KiB); the client puts them together and starts again if the picture moves on under it.
* **Not built:** the daemon serves them only when it was started with an assistant and cameras for the account (`uiserve::Facets`); a UI program outside the repository has not been run against a real machine.

## 16. Booted proof (F-SPLIT-03, alpha.10, lane B1, 2026-11-24)

The first QEMU boot of `iyakki.ui=process`. Image: the alpha.8 base root and kernel with the alpha.10 core (`iyakki`, device profile, musl) and `iyakki-ui` (`--features socket-shell`) laid over it as an extra cpio (the autotest recipe). Evidence: `~/iyakki-work/autotest/b1-*` (outside the repository).

**Does the image ship it?** No. `post-build.sh` installed `IYAKKI_UI_BIN` when a build set it, but nothing in `build.sh` ever built the program. Now `dist/buildroot/ui-program.sh` builds it (`cargo build -p iyakki-ui-bin --features socket-shell`, musl), `IYAKKI_WITH_UI_PROGRAM=1` makes `build.sh` do so and `lean-image.sh` takes `IYAKKI_UI_BIN=` for a lean image. The mode is off unless `iyakki.ui=process` is on the kernel command line (GRUB `e`) or `IYAKKI_UI_PROCESS=1` wrote `/etc/iyakki/ui-process.enabled` into a test image. `dist/buildroot/test-ui-program.sh` checks the recipe (run by `iyakki-relcheck::release_image`).

**What the boot found (all fixed, with tests):**

1. The boot screen was never told to let go of the display in process mode, so the splash and the program drew on the same framebuffer (torn screen, the splash over the launcher). The steps the shell thread did when it started (end the boot screen, tell the boot loader the start worked, live-restart healthy report, data migrations, display probe) are now one function, `desktop_start_steps`, run by the thread and, before the program starts, by `start_ui` (test `ui_start_tests`). Before this fix process mode also never confirmed a start to the boot loader.
2. The reaper of PID 1 (`waitpid(-1)`) took the program's exit status: the audit said "gone (No child process)". Supervised children are now skipped (`keep_supervised`/`release_supervised`, `reap_children` peeks with `WNOWAIT`; test `iyakki-core::reap_supervised`). The audit now reads `service.exit ui: signal: 9 (SIGKILL)` and `exit status: 5`.
3. The core closed a connection after 100,000 calls (`MAX_CALLS_PER_CONNECTION`). The program makes several hundred calls a second on its one connection, so after about four minutes it lost the core, ended with status 5 (`CoreWatch`) and the person was back at the sign-in screen, again every five minutes (booted: exit 5 at 219.9 s and 522.5 s). `call_cap` leaves the cap for the catalog's pace and lifts it for the first-party pace (`FIRST_PARTY_RATE`); tests `server::cap_tests`. The exit status 5 of `CoreWatch` was therefore seen on a booted machine (that way), and with the fix it no longer happens by itself.

**What the checks prove** (`dist/qemu/session-checks.list`, profile `ui_process`; scenarios `F-SPLIT-03`, `b` to `e`; run `session-checks.py IMAGE --only ui_process_tree,...` with `IYAKKI_CLIENT` and `IYAKKI_QEMU_ROOT_KEY`, or `./run.sh autotest --profile qemu --ui-process --rows ...` for any scenarios):

| Check | Result |
|---|---|
| `ui_process_tree` | process 1 is `/sbin/init` (the core), `/usr/bin/iyakki-ui --socket /run/iyakki/ui/ui.sock --fb /dev/fb0 --restore` is its child (user root), the core has no `iyakki-shell` thread, the audit has `service.start ui pid N (start 1)`, `dev state` reads the program's screen through the core |
| `ui_process_screen` | Settings and a tile draw through the socket, a theme change on its screen is measured, FLOWS says it is not available in this program (D-SPLIT-03-UNSERVED) |
| `ui_process_socket` | folder `drwx------` and socket `srw-------`, uid 0 both, the program's user; the dev shell's unprivileged account is refused at the folder (`Permission denied`); with the modes opened by root for the test, `iyakki-ui --socket` as that account gets `Connection reset by peer` from the core (the `SO_PEERCRED` lock), modes restored |
| `ui_process_restart` | `kill -9` of the program: audit `service.exit ui: signal: 9 (SIGKILL)`, `service.start ui pid N (start 2)`, parent still the core; the screen returns at the sign-in screen (the program's session is gone; it signs in again by typing the scratch password) |
| `ui_process_stays_up` | 420 s of uptime, no exit of the program by itself |

How the dev API works in process mode: the Settings page that switches developer mode on and shows the pairing code is NOT served over the socket (it says "unavailable: this core does not serve this call"). So the guest is paired in the usual mode on a data volume and restarted with `iyakki.ui=process` on the same volume (pairing, grant and developer mode are kept); after that `dev state`, `dev input` and `dev shell` work through the core. A root door (`iyakki.ssh=1`, a throw-away key whose public half is the image's `/etc/iyakki/authorized_keys`) is used for what the dev shell's unprivileged account cannot do (kill, file modes).

**Not proven on a booted machine:** the core dying (PID 1 cannot be stopped, a live restart of the core is off by default) beyond what is above; the peer check for a non-root peer that passes the file mode was proven only with the modes opened by root; real hardware (a real display, touch, GPU) stays Manual. The program's stderr goes to `/dev/null` under the supervisor, so the reason for an exit (only its status is audited) is lost.

**Sizes** (`lean-image.sh --layers`, squashfs zstd level 3, device-profile programs, alpha.8 base root): base 417.1 MB, core 63.7 MB, ui 46.4 MB. The core layer still holds the whole `iyakki` program (the shell thread is still inside it), so the ui layer is an addition of the second copy of the shell, not a split of the first; the ui layer is the one a UI-only change would replace.

**Startup** (3 boots per mode, `~/iyakki-work/autotest/b1-measure`): kernel clock at the boot screen's end 3.4 to 3.6 s in both modes; in process mode the supervisor starts the program 0.05 to 0.1 s after that. The first frame the shell draws (the create-administrator screen, found by screenshot and OCR) was seen at 7.2 to 7.3 s of host time in both modes, the resolution of the polling (about 2 s), so no difference is measurable at this resolution. These are counts and logs, not a stopwatch assertion.

Same suite in both modes (`./run.sh autotest --profile qemu --rows ...` without and with `--ui-process`, 9 screen-driving scenarios that apply to the qemu target, evidence `~/iyakki-work/autotest/b1-compare/{thread,process}`): F-AI-17, F-APPSTORE-08, F-DEVT-05 and F-RAG-08 give the same PASS in both modes; F-A11Y-05 and F-NET-06 PASS in the usual mode and FAIL in process mode with "timed out waiting for app=Settings (saw Home)", the key sent by `dev input` never reaching the program (the first KNOWN-ISSUES draft above); NEEDS-HUMAN and NOT-APPLICABLE rows are the same in both runs.

## 17. The UI program is the default of the image (F-SPLIT-03, F-SPLIT-07, alpha.11, lane UI-SPLIT, 2026-11-27)

Owner demand 2026-11-27: the UI is split from the core within one week; the split is the PROCESS (shell and native apps as the program `iyakki-ui`, supervised by the core, every call through the core contract), not the migration of every app to the UI SDK (D-SPLIT-10-DEFAULT in [ALPHA-8-DECISIONS.md](ALPHA-8-DECISIONS.md)). This section is what is true now, measured on a booted guest.

**What changed.** `uiprocess::mode` answers `Process` whenever `/usr/bin/iyakki-ui` is in the image. The way back is `iyakki.ui=thread` on the kernel command line (one boot), the file `/etc/iyakki/ui-thread.enabled` (that image) or an image built without the program (`IYAKKI_WITH_UI_PROGRAM=0` for `build.sh`, `repack.sh`, `quick-push.sh`; `IYAKKI_UI_PROCESS=0` for `lean-image.sh`). The three build scripts build and carry the program by default and STOP when it does not build; `lean-image.sh` refuses an image without it. The old flag file `ui-process.enabled` is gone. Six quick crashes still make the core run the shell as a thread, so the person is never without a screen. Tests: `iyakki-core::uiprocess::tests`, `dist/buildroot/test-ui-program.sh`, `dist/buildroot/test-quick-push.sh`.

**What was found by booting it and fixed here** (every fix has tests; the ratchets `ui_agent_uses`, `kernel_single_reader`, `dependency_ratchet`, `layer_split` were not touched and pass):

1. `iyakki dev input`, `iyakki dev run`, the DEV sign and the shell-access question never reached the program: the shell's hand-off with developer mode (`AgentFacets::devmode()`) answered the quiet defaults. Now one hand-written object `DevModeFacet` (`iyakki-ui-rpc::served_devmode`, D-SPLIT-10-DEVMODE) carries it; an answer that needs a right carries the named account's own policy, written by the core. Tests: `tests/served_devmode.rs` (loopback, a fake facet, two real accounts), `served_auth::RULES`.
2. After a kill of the program the person was at the sign-in screen with every app lost, also on a developer machine with the switch on: `Core::session_resume()` was the quiet default in the program. Now the core's ticket is served as `CoreSession` (`served_resume`, D-SPLIT-10-RESUME): who is signed in (the account of the connection), which apps are open, the unexpected-end note; every change of the switch is an audit line of the core. Tests: `tests/served_resume.rs`, `SocketCore::with_resume`.

**What was measured** (QEMU x86_64, KVM, 4 GB guest, 2 vCPU, the same image base with the alpha.11 core and program laid over it as an extra cpio; the PC ran other lanes' guests at the same time, so seconds are only good to about 3 s; evidence outside the repository under `~/iyakki-work/ag-uisplit/`):

| | old way (`iyakki.ui=thread`, one program) | default (core + `iyakki-ui`) |
|---|---|---|
| first frame the shell draws (host clock from QEMU start, 3 boots) | 14.1, 7.5, 7.4 s | 11.3, 11.3, 13.3 s |
| kernel clock when the boot screen ends | 10.1, 5.4, 4.7 s | 6.8, 6.3, 8.3 s |
| program started after the boot screen ended | no program | 0.04 to 0.10 s |
| resident memory of process 1 (PSS) | 149 MB | 132 MB |
| resident memory of `iyakki-ui` (PSS) | none | 119 MB |
| total of the two | 149 MB | 251 MB |
| guest MemFree after 60 s | 2.44 GB | 2.35 GB |
| `iyakki-ui` kill to the next program started by the core | n/a | 2.7 s (pid 181 to 18844) |

The default costs about 100 MB of resident memory and nothing measurable in boot time. The reason is in F-SDK-721: the core still links the shell for the fall-back thread, so the shell is in two files (core 154 MB, program 96 MB, device profile) and the core's resident copy of what the shell shares is not freed. In the layered image the ui layer is 46 MB compressed (measured 2026-11-24, section 16), the core layer 64 MB.

**What works booted in the default** (QEMU session checks of the profile `ui_default`, `dist/qemu/session-checks.list`; the first boot of the profile uses `iyakki.ui=thread` to pair, the second boot has NO `iyakki.ui` at all):

* `ui_default_thread_way_back`: with `iyakki.ui=thread` the image holds `/usr/bin/iyakki-ui` and does not run it; process 1 has the three `iyakki-shell` threads.
* `ui_default_tree`: no `iyakki.ui` on the command line; process 1 is the core, `iyakki-ui --socket /run/iyakki/ui/ui.sock --fb /dev/fb0 --restore` its child; no shell thread in the core; the screen is read through the core's `dev state`.
* `ui_default_input`: `iyakki dev input key s` opens Settings in the program, `key Esc` goes home, a tap is accepted.
* `ui_default_scenarios`: `home-launcher`, `settings-pages`, `model-picker` and `firewall-page-text` PASS on the program. `settings-wheel-scrollbar` (ERROR: the Settings page is called "Backup and restore" now, two buttons match "Backup") and `settings-wheel-network` (FAIL: the wheel does not move the page, difference 0.03) end the same way in the OLD way on the same image (control run, `iyakki.ui=thread` for the whole session): they say nothing about the split and are listed as known in the check. The scenarios `settings-sdk-open` and the Appearance and Display ones named in the task are not in this tree (Settings has no `Display` or `Appearance` page in this build: those scenarios skip).
* `ui_default_socket`: folder 0700, socket 0600, an unprivileged peer is refused at the folder and, with the modes opened by root, by the kernel's peer check.
* `ui_default_restart`: `kill -9` of the program: the core audits `service.exit ui: signal: 9`, starts it again; the screen is back (at the sign-in screen when no resume ticket exists).
* `ui_default_resume`: with developer mode on and the switch on, a kill of the program puts the person back at the open app (Calendar) without the password: PASS in the guest (the core's ticket exists, the core starts the program again, Calendar is open again).
* Profile `ui_devpage` (F-SDK-720; no `iyakki.ui` at all, the guest is never restarted, so the whole set-up goes through the program's own Developer mode page): `ui_devpage_paired_by_default` (account typed, developer mode switched on from Settings, pairing code read off the screen, computer paired, shell request answered on the page, `dev state`, `dev screenshot`, `dev input tap`, `dev whoami` work), `ui_devpage_page_opens` (status and port lines come from the core), `ui_devpage_scope_toggle` (a scope on and off, the core audits `devmode.ui.set_scope` twice and the page its own grant and revoke lines), `ui_devpage_trust_switch` (the trusted-computer switch on and off, audited). 4 of 4 PASS on 2026-11-28. Found while writing them: `dev input key Esc` on Home signs the person out (known, memory of the dev input rule); the check uses a tap.
* The tile walk (`explore2.py`, a throw-away script outside the repository, 2026-11-27): 39 of 40 launcher tiles open in the program (the program reports the app in front; for 31 of them it also reports the text of the screen, the other eight - CHAT, CLI, EDIT, BROWSER, AI IDE, DATA, TALES, VOICE - draw no text that `dev state` can read): CHAT, RAG, MCP, CLI, EDIT, RUNS, USERS, BROWSER, RADIO, SKILLS, NET SCAN, MESH, USAGE, SYSTEM, CALENDAR, MEDIA, AI IDE, DATA, TALES, STORE, DASH, FLOWS, VOICE, DISKS, K8S, LINUX WINDOW, LAB, GIT, DOCTOR, LEARN, DEV TOOLS, REMOTE FILES, CAMERAS, PDF, AUTH, SAMPLE, MARKDOWN, FIREWALL, CHECK-UP. None says "not available in this UI program yet": FLOWS, TALES, LAB, STORE, RADIO and MEDIA, which section 14b listed as unserved, are served by now (the tile walk shows their real screens). CAMERA stayed on Home (the guest has no camera; not compared with the old way).

**What this does not prove.** Opening a tile is not using it: sound output, a browser page, the camera, file access and the SDK apps' data were not exercised on the guest beyond "the tile draws". Real hardware (display, touch, GPU, sound card) is Manual. The peer check with a non-root peer that passes the file mode was proven only with the modes opened by root. `iyakki dev push-apps` of `/usr/bin/iyakki-ui` and a live restart of the core with the program running were not run.

**What still blocks calling the split finished** (rows in FEATURES.md, all planned):

1. F-SDK-720 is DONE (2026-11-28, D-SPLIT-10-DEVMODE-API): the Developer mode page is served as six objects and a computer is paired on the default build; see the `ui_devpage` checks below. What remains of it: the guest runs cover pairing, one scope and the trust switch, not the relay, the firewall, the grants or a plain person.
2. F-SDK-721: the core still links the shell and the apps (fall-back thread, `iyakki-compose`), so the core layer is not smaller and about 100 MB of memory is used twice.
3. F-SDK-723 (part 1 done 2026-11-28, D-SPLIT-10-FACETS in [ALPHA-8-DECISIONS.md](ALPHA-8-DECISIONS.md)): `app_data`, `desktop`, `monitors`, `files`, `home_files`, `app_actions`, `app_events` and `terminal` are served over the socket (objects `CoreAppData`, `CoreDesktop`, `CoreMonitors`, `CoreFiles`, `CoreHomeFiles`, `CoreAppActions`, `CoreAppEvents`, `CoreTerminal`; the person is the account of the connection, every change is a core audit line, paths are confined by the core). STILL quiet in the program: `host`, `cloud`, `ui_socket`, `braille`, `media`, `browser`, `audio_route_at` (list with reasons: `iyakki_ui_rpc::QUIET_FACETS`; a golden test fails when a new `Core` method is neither served nor listed). Booted: `ui_default_app_data_restart`, `ui_default_files_view`, `ui_default_terminal_view`.
4. F-SDK-722 (code written 2026-11-28, D-SPLIT-10-COMPAT): the compatibility report of Doctor lists the peers for administrators in the program through `DevModeFacet.compat_lines_admin_v1` (the account signed in on the connection, refused and audited otherwise); proven on a loopback socket with a fake facet, not yet on a booted image.
5. F-SDK-724: no automatic comparison of every tile between the two ways.

## 12. Ports that read files: `Core::port_files()` (F-SDK-1300, F-SDK-1301, lane S10, 2026-11-29)

The ports of SDK apps and native pages in the program no longer open files or read `/proc` themselves. The facet `port_files` (served as `CorePortFiles`)
answers `stat`, `read`, `list_ext`, `list_dirs`, `remove_inside`, `config_get` and `config_set` for the signed-in person: the account is held to the one signed
in on the connection, the person's file rules are the core's (read from the accounts, never from the program), a read is audited by name and size, a
refusal by names, and the machine's `mesh` config is written by an administrator only. The `host` facet answers `release_text`, `av_bridge_map`,
`family_usage(pid)` (for a person who may use Linux windows) and `t2_mic_hidden`.

`crates/iyakki-core/tests/ui_port_fs_ratchet.rs` holds the twelve port files to the list `tests/data/port_fs_access.allow` (only shrinks). What is still
there: `hostfiles_sdk.rs` (F-SDK-1460) and the `sys_root` hand-out of `store_port.rs` (F-SDK-1461).

## 18. The assistant's run engine below the apps: `iyakki-chatrun` (F-SDK-1483, lane S12, 2026-11-29)

The chat run the UI socket serves (`CoreRunStarter`, `core_run`) and everything it calls moved from `iyakki-apps` into the new crate `iyakki-chatrun`, which sits
between the agent API and the apps (layer `ui` in `dist/scripts/crate-layers.txt`, like `iyakki-shellenv`: it uses the drawing-free parts of uikit; it names no agent, no shell and no app crate: `the_run_engine_lives_below_the_apps_and_the_image_tree_holds_no_apps`).
The core's image tree (`cargo tree -p iyakki-core --no-default-features --features device`, with and without `web`) now holds neither `iyakki-shell` nor `iyakki-apps`;
`apps-wiring` of the composition root stays for the dev and in-process paths (`ui-thread`, `web-inprocess`).

* The context of an app is `iyakki_chatrun::apps::RunCx` (what `AppCx` was: the session, the services, the model, the audit log, `core`, `agent`, `os`). The apps keep
  `AppCx` as `pub struct AppCx(pub RunCx)` with `Deref`, so `cx.session`, `cx.b4()` and every `impl SomePort for AppCx` read as before (the orphan rule keeps those
  impls on a type of the apps). An engine function takes `&RunCx`; a call with a `&AppCx` coerces.
* Moved with it, each left as a re-export so no tile path changed: the chat tool modules (`chat_*`), `tool_chain`, `core_run`, the browser's stored choices the tools
  edit (`browser_config`, `browser_data`, `browser_forms`, `browser_media` data half, `browser_thumbs`, `browser_report`, `site_apps`, `browser_block`, `browser_badsites`,
  `browser_plugins`, the header rules and the downloads folder), the camera module (V4L2, `crate::camera`), `display`, the screen-features gate (`memgate`), the camera hub of the
  assistant's tools, the remote files manager, the platform handle, the browser cache budget, `StorePolicies` and `AuditLogSink`.
* What the engine cannot reach any more is given to it, not read from a global: the process-wide agent handle is the context's `agent` (or the composition root's one
  `agent_arc()`); the live input layer (key repeat, touchpad, pointer speed) is a hook (`iyakki_chatrun::live_input`) that a program with an input layer installs and a core
  without a screen does not have: a keyboard or pointer change made by chat then writes the settings and the kernel only, and the screen program applies it from there.
* The tools the SDK apps declare (`tool_specs`, `run_tool`): the engine lists and routes them through an `AppToolHost` the screen program installs (`app_tools`, F-SDK-1605): a
  name the host did not list for this person is never forwarded, an asking tool shows the chat's card, every call leaves one audit line. The host that answers over the socket is F-SDK-1781, written 2026-11-29 (section 13, D-APPTOOLS-01).
`crates/iyakki-core/tests/ui_port_fs_ratchet.rs` holds the twelve port files to the list `tests/data/port_fs_access.allow` (only shrinks); since lane H
(2026-11-29) the list is EMPTY.

Host files (F-SDK-1460, lane H): `Core::host_files()` (`HostFilesCore`, served as `CoreHostFiles`) answers the Host files app: availability, consent, the
host home, the shares (`link`, `set_write`, `unlink`), the listing, `resolve`, `is_dir`, the statistics job, `plan`, the import job (`copy_start`,
`copy_poll`), `export` and `stage_bytes`, for the signed-in person. Every path the program names is canonicalised in the core and must be inside the
host home and not hidden; the destination of an import is the person's own `Uploads` folder named by the core; the file an export reads must pass the
person's file rules; a refusal is the audit line `host.refused` by names; the lines of consent, share, import, export and staging are the core's.

Kernel facts of the Store (F-SDK-1461): `host().camera_firmware_hardware()` and `host().firmware_pack_present(pack_id)` replace the `sys_root` hand-out.
The pages that were handed `proc_root` or `sys_root` were named exactly by a second ratchet (`host_root_handouts.allow`, F-SDK-1820); since lane H3
(2026-11-29) that list is EMPTY and the two calls are gone from the host facet.

The machine's own devices (F-SDK-1820, lane H3): the `host` facet answers, for any signed-in person, `backlights(kind)`, `apple_keyboard()`,
`touch_screens()`, `microphones()`, `cameras()` and `t2_microphone()`; and, for an ADMINISTRATOR only (the core reads the account's policy, never the
program), `backlight_step(kind, op)`, `backlight_test(kind)`, `apple_keyboard_apply(saved_keyboard_settings_json)`, `touch_probe(level)` and
`set_t2_microphone(on)`. Every change is an audit line by names (`host.backlight`, `host.keyboard`, `host.touch`, `host.t2mic`), a refusal is `host.refused`;
a setting's value is never in a line. No call takes a path: an extra argument is refused on the wire. The step curves and the one writer of a light live
in `iyakki-core-local::backlight`; the pages (Settings keyboard and function keys, Voice, Browser devices, the Browser's microphone and camera lists)
call `host()` and show what the core answers. The chat tools were already the core's (`keyboard_set` asks first and ends in `apply_keyboard`, which
now asks the core to write the Apple drivers).

## 13. A browser tab of another account (F-SDK-1443, lane H3, 2026-11-29)

The apps' process-wide handles (`iyakki_apps::agent()`, `host()`, `file_scope()`) are the program's FIRST connection to the core. A browser tab of another
account has a connection of its own (the core binds "who signed in" to a connection), so `iyakki-ui-bin::socket_shell::session_tab(path, account)`
builds, besides the tab's shell environment, a `iyakki_apps::tab::TabHandles` over that one connection: the agent facade, the host facts, the file
scope, the services and the core handle. The tab's worker thread enters it (`tab::enter_tab`); while entered, the three accessors, the shell's core
factory and its services factory answer the tab's handles. The main screen never enters one and keeps the static handles. When the tab ends the
worker closes the tab's socket (`Rpc::close`); the handles (a few small objects) stay for the rest of the program (`TabHandles::leak`). A worker
thread an app starts does not inherit the tab (a thread-local): it must be started through `tab::inherit`, otherwise it asks the first connection, which
the core refuses for another account (never another person's answer). The apps and the shell start their worker threads through `tab::spawn` or `tab::spawn_named` (F-SDK-2332, ratchet `worker_threads_ratchet`).

## 13. The tools of the open SDK apps: `Core::app_tools()` (F-SDK-2480, D-APPTOOLS-01, lane E, 2026-11-29)

An SDK app writes `tool_specs` and `run_tool`; the app lives in the program, the assistant's tool list and the approval card in the core. The facet `app_tools`
(served as `CoreAppTools`, a golden-listed served facet) is the bridge and the core stays on top of it: the program publishes the tools of its open apps and polls
for the calls the assistant made (nothing flows from the core to the program except as the answer of a poll), the core merges the list into the assistant's
under the app's id (`pdf__pdf_view_open`), shows its own card for an asking tool, offers a tool only for an app the person's policy allows, and audits by names.
No program connected means no tools. The decision and its limits: D-APPTOOLS-01 in [ALPHA-8-DECISIONS.md](ALPHA-8-DECISIONS.md). In the code: `iyakki-core-api::apptools`
(the broker), `iyakki-ui-rpc::served_ui_events` (served and remote ends), `iyakki-chatrun::apps::app_tools` (`BrokerHost`, the policy filter), `iyakki-shell::shell_app_tools`
(the program's side).

## 14. The rest of the split in code (lane M, 2026-11-29 to 2026-11-30)

What the last rows of the split needed, and where each went:

* **Function keys, Touch Bar sliders, screen saver, radio keys (F-SDK-2330).** The shell no longer writes `/sys` for them. Brightness and keyboard-light keys
  ask `host().backlight_step`, the Touch Bar sliders `host().backlight_set(kind, percent)` and read `host().backlights(kind)`, the WiFi, Bluetooth and airplane
  keys read `host().radio_switches()` and ask `host().radio_toggle(kind)`, and the screen saver's dim, off and back is `host().panel_hold(op)`. The rules, kept in
  `served_ui_host.rs` (D-DEVICEKEYS-01): over the machine's own screen connection a step, a set, a radio toggle and the panel hold work for whoever is signed in there (also nobody at the sign-in screen for brightness and the hold, not for the radio keys), over any other connection they are an administrator's (audited by names:
  `host.backlight`, `host.radio`); the reads need somebody signed in; the panel hold can only dim to a
  percent of what the panel was, switch off, put back and repair at start, keeps the old value in the core's own RAM file (`iyakki-core-local::panelhold`,
  `/run/iyakki/backlight-restore`) and audits a change of state (`host.panel`). The one `/sys` folder left in `FnState` goes to the Apple keyboard and Touch Bar
  mode calls of the agent facade (F-SDK-3201). The core knows the screen connection from the transport of the call (`Host::call` notes the UI socket, `Registry::on_screen`), never from the program. F-SDK-3202 (KI-2304) holds the test status.
* **Chat tools for the device tests (F-SDK-2331).** `keyboard_light_test`, `screen_dim_test`, `touch_screen_probe` and `t2_microphone_set` (with the free
  `t2_microphone_status`): `iyakki-chatrun::apps::chat_devicetest`, each through `host()`, each change asking first, for administrators.
* **Worker threads (F-SDK-2332).** `iyakki_apps::tab::spawn_named` beside `tab::spawn`; every worker thread of the apps and the shell starts through one of the two,
  and `iyakki-core/tests/worker_threads_ratchet.rs` fails on a bare `thread::spawn` or `thread::Builder` (five listed lines: the wrapper, two test-only trimmers and
  two scoped input threads of the screen loop).
* **Recordings at sign-in (F-SDK-2310).** The core starts them: `Host::with_sign_in_hook` runs after `ServicesHandle::on_login` and `on_resume` have opened the
  vault, and `iyakki-compose::rpc` sets it to `iyakki_chatrun::apps::cameras::resume_in_core` on a thread of its own.
* **The sound doctor of a served page (F-SDK-1800).** `View::sound_look(playing)` and `View::sound_end_holder()`: the core (which owns the helper) reads the
  page's playback streams and answers in words (`SoundLook`: the engine's state, the name of another program that holds the speaker and whether it plays; no
  process id), the doctor decides in the program as ever, and ending an idle holder is a call back to the core, which finds the holder itself.
* **Browser sign-in (F-SDK-1753) and the mode page (F-SDK-1750).** `Gate::begin_login` checks the password, the server decides the mode, and only the screen
  picture opens a screen session in the program; the Remote client mode page is a panel of its own for everyone.
* **The agent facade of the program and its quiet accessors (F-SDK-6700, KI-1096, KI-1097, lane G2, 2026-11-30).** The Login button of Settings > Agents started nothing in
  the program because `RemoteAgentApi` left `ext_login()` at the quiet default. Now `ServicesHandle::core_ext_login` gives the object `CoreExtLogin`
  (`iyakki-ui-rpc::served_extlogin`): `login_home`, `start(agent, method)` (the program sends two words; the core reads the program from the machine's own agent
  settings, the home from the signed-in account and builds the command with `iyakki_extagentx::login::spec`; an agent other than `claude-code` and `copilot`, a
  method other than `subscription`, `console` and `sso`, and any extra argument are refused in words), `logout(agent)`, and the relay calls (`relay_open` with one
  of the two agent names, `relay_port`, `relay_take_submitted`, `relay_rearm`, `relay_finish`; the relay is one per machine and only the account that opened it may
  take, re-arm or finish it). `start` returns one `CoreLoginSession` per sign-in (`snapshot`, `send_code`, `cancel`): the account's own, two at a time, ended when the
  handle or the connection goes (the core's `LoginSession` cancels on drop). The page calls `ExtLoginFacet::start_named(agent, method, spec)`; the in-process facet
  runs the spec the page built, the program's facet ignores it, so a program cannot choose a path or an argument by construction. Audit: `extlogin.start`, `code`,
  `cancel`, `end`, `logout`, `relay` by names, never an address, a code, a token or the relay's token. A core that serves none gives a facet that refuses with the
  core's reason, and a start with no handle is now words on the page (Phase::Failed), not an endless "Starting...". The golden
  `iyakki-ui-rpc/tests/agent_facets_quiet.rs` reads the traits and `agent_api.rs`: every `AgentFacets*` accessor is served or in `LEFT_QUIET` with its reason (33 are
  listed, 31 of them called by a page: KI-1097, rows F-SDK-6701 to F-SDK-6731), the list may only shrink, a "no page uses it" claim is checked against the sources, and the
  empty `impl ... for RemoteAgentApi {}` traits are a known list. Ran: see the row F-SDK-6700.

* **The program asks nothing of `/sys` (F-SDK-3201).** `KeyboardAppleFacet::apply_saved` and `restore_saved_touchbar_mode` write the core's own driver files; the
  shell names no folder, and `FnState` has no `sys` field. A keyboard change made elsewhere (chat in the core) is found by the shell's heartbeat within a second and
  written at once (F-SDK-1782): the settings it reads are the core's snapshot, so no push call was needed.
* **Jobs of the list tiles (F-SDK-3200).** `iyakki_uikit::tilekit::Job::spawn` starts a thread below the apps; the program installs a wrapper
  (`set_job_wrap`, over `tab::inherit`) so the job draws for the tab that started it. `worker_threads_below_apps.rs` keeps that and the audit result of the
  web, camera and frame crates (no public function takes a `Send` closure).
* **"Stop it?" for a served page (F-SDK-3203).** The core's `look` names the program that plays on the speaker; the program asks the question with that name
  (`Who::Outside` with pid 0), and the answer is `View::sound_stop_holder(name)`: the core finds the program again, ends it only while it still plays and still has
  the name, and says what happened. The program never names a process.
* **Frame pictures (F-SDK-1752).** `iyakki_remoteframe::pic::reencode`: the core decodes the fetched picture and writes a new PNG, at most 1600 pixels on a side;
  nothing of the fetched bytes is passed on.

Not done in code, with their rows: F-SDK-1444, 1751, 1754, 1801 (see FEATURES.md), the pinning of the frame's address (F-SDK-6500) and the parked input and
framebuffer moves (F-SDK-1362, 1380, 1381).
