---
name: iyakki-os-development
description: Work on the IYAKKI operating system itself (this repository): find your way around the crates and docs, keep FEATURES.md honest, build and test on the right host, avoid the mistakes that broke real gates, build and boot-test an image, push it to real hardware, and record the result. Use for any change to IYAKKI code, images, tests, the feature matrix or a release.
---

# IYAKKI OS development

IYAKKI is an AI-first operating system: a Rust workspace (`crates/`), a Buildroot-based image (`dist/buildroot/`), an in-house UEFI boot loader (the separate `iyakki-boot` folder), and a feature matrix (`FEATURES.md`) that says what is built and how well it is proven. This skill is the working method. The project's own rules live in `README.md`, `CONTRIBUTING.md`, `BOUNDARY.md`, `ALPHA-GATE.md` and `docs/development/LANE-RULES.md`: read `LANE-RULES.md` before you change code.

## The core rule

Everything goes through the IYAKKI core (owner, 2026-11-14): the app layer never touches Linux or a device directly; it calls the core API, the core asks for the permission (capabilities, broker, approval card), logs the decision, then acts. See docs/development/LANE-RULES.md, "The core rule". Ratchets only shrink.

## 1. Principles (owner decisions)
- Build in-house; permissive licences only (`cargo deny` is part of the gate). Third-party tools (a coding agent, ffmpeg, a vendor firmware) are downloaded from the vendor at the person's click and are never shipped.
- Every user-facing feature has a chat tool, and anything that changes the machine asks for approval on the person's screen (hard asks: every time, never covered by a session grant).
- No personal names, home paths, IPs, usernames or secrets in the repository, in commit messages or in built images. Commits use the project's noreply identity and end with the `Co-Authored-By` line the tooling asks for.
- Never raise a number by reading names: a Test level goes up only for what was run. Never relabel a row to hide unwritten code.
- Tag, release and public pushes happen only on the owner's word. Do not push to the public remote from a working branch.

## 2. The feature matrix (`FEATURES.md`)
- One row per feature: ID, Feature, Phase, Status, Pri, Impl/Test, Manual, Tests, Notes. Impl means the code is implemented ("fully written"); Test is 0/30/50/70/100 (50 is the ceiling for fakes, 100 needs a real run); Manual is none, needed, `passed <date> <machine>` or `failed KI-nnn`.
- `done` needs Impl 100, Test 100 and Manual none or passed. Everything else with work done is `partial`; planned rows start at 0/0.
- After any edit run `python3 dist/features/migrate-impl-test.py` (rewrites the totals line) and `cargo test -p iyakki-core --test feature_matrix`.
- `docs/development/partial-ceiling.txt` may fall, never rise except for new rows listed in `partial-ceiling-raises.txt`. Bugs get a KNOWN-ISSUES entry (KI-nnn); a new feature gap gets a row, not a note.
- Splitting a row: the built part stays (and may reach done), the unbuilt part becomes a new planned row.

## 3. Where things are
- `crates/iyakki-core`: PID 1, boot, the contract tests (`tests/feature_matrix.rs`, `boundary.rs`, `dependency_ratchet.rs`). `iyakki-agent`: services, tools, settings, the assistant. `iyakki-shell`: the screen, tiles, Settings, input. `iyakki-uikit`, `iyakki-web` (in-house browser engine), `iyakki-js`, `iyakki-flow`, `iyakki-usb` (installer), `iyakki-storage`, `iyakki-vt`, `iyakki-remote`, `iyakki-link`, `iyakki-relcheck` (release checks).
- `dist/buildroot` (image, lean image, packs, QEMU tests), `dist/release` (gate scripts), `dist/hwtest` (hardware recipes), `dist/site` (the public progress page generator), `dist/skills` (skills that ship inside the OS).
- `docs/development/` holds plans and triage (start with `PARTIALS-TRIAGE-*.md`, `IMPL-RULE-*.md`, `LANE-RULES.md`).

## 4. Hosts and the one-build rule
- Build practice (hosts, `rcargo`/`mcargo` in dist/buildhost, cleanup after every run, `--retire` when a lane ends, the compressed build disk, the gate): docs/BUILD-PRACTICE.md.
- Compiling is heavy. Keep one build at a time on the main machine; use extra build hosts for parallel work: macOS hosts compile and run unit tests but cannot run Linux-only code, so a Linux host with KVM and QEMU is the faithful test runner (`dist/release/setup-linux-host.sh` prepares one if present).
- Move work between machines with `git bundle` (create on one side, `scp`, `git fetch bundle branch:branch` on the other). Branch per lane, merge in a scratch worktree, then fast-forward the main working tree.
- Cargo runs with `CARGO_INCREMENTAL=0` and `TMPDIR=<repo>/target/tmp` (`dist/release/env.sh`); builds refuse to start with under 40 GB free. Prune old targets after use.
- On macOS: `ulimit -n 10240`; use `perl -e 'alarm N'` for time limits; the `iyakki-shell` lib test binary crashes in `backend::` tests, so run it by module filter; accepted sockets inherit non-blocking mode.

## 5. Checks (run before you hand work over)
- `sh dist/release/check-linux-cfg.sh` (type-checks the Linux targets from any host, 0 warnings) and `bash dist/release/compat-check.sh` (surface, core API, fixtures, test hygiene).
- `cargo test -p iyakki-core --test feature_matrix --test boundary --test dependency_ratchet` and `cargo test -p iyakki-shell --test poison_scan --test safeclamp_scan`; plus the tests of the crates you touched.
- The full gate is `./run.sh alpha-check` (about 1.5 h on a Linux machine with KVM: builds, zero warnings, workspace tests with a rerun of failures, compat gates, window build, macOS cross-check, wasm engine, licences, SBOM, three QEMU tests). A test that fails in parallel but passes alone is a flaky test and fails the gate unless it is listed in `dist/release/known-flaky.txt`: fix the cause instead.
- Compare any failing test with an unmodified checkout before calling it a flake.

## 6. Mistakes that failed real gates (do not repeat)
1. Temp folders: the gate puts `TMPDIR` inside the repo, so "a folder with no Cargo.toml/.git above" is not true by default. Use `testdir::outside_project`.
2. Unix socket paths over about 100 bytes fail on Linux (SUN_LEN): use a short `/tmp` folder.
3. Tests that depend on the wall clock between two draws, on a countdown, or on a background thread finishing: freeze the clock, join or poll with a bound.
4. Font-dependent layout expectations: Linux and macOS draw different widths; scroll the page (generic body scroll bar) instead of asserting positions.
5. `.clamp(` with computed bounds in the shell crate panics when min > max: use `.clamp_safe(`.
6. `.lock().unwrap()` in non-test code: use `.lock().unwrap_or_else(std::sync::PoisonError::into_inner)`.
7. `iyakki-shell` tile code must not read `/proc`, `/sys`, `/dev` or use `iyakki_devctl` directly (dependency_ratchet): go through a wrapper or the agent crate.
8. New files that spawn processes or touch the base OS need a `BOUNDARY.md` row; new public consts/types may need a `compat-surfaces.txt` row; a core API addition needs `IYAKKI_CORE_SURFACE_WRITE=1` to regenerate the snapshot.
9. Tests must not read the real HOME without a `// home-ok: why` comment.
10. A fix to a security tightening must not lock a person out: when home folders were made private, accounts with no passwd entry lost access to their own home. Check both sides of an ownership change.

### Unit test practice: lock what is shared, release it when the test is done (owner 2026-11-19)
- Any test that touches a resource shared by the whole test process (environment variables, current folder, a process-wide hook or override, the audio mixer, input state, the clipboard, the cluster, a fixed port, a clock override) takes a named lock first, with `iyakki_testkit` (a guard that tolerates poisoning), and holds it only as long as the test needs the resource.
- Release the lock, and give the resource back, as soon as the test is done or no longer needs it: let the guard drop at the end of the test, or earlier in an inner block. Restore what you changed (environment, hooks, overrides) in the guard's drop, so a failing test cannot leave it set for the next one.
- Never rely on tests running in a lucky order or on a sleep; use one lock for each kind of resource so unrelated tests still run in parallel. Do not hold two locks in different orders in different tests.
- A test that needs a tool the machine may not have (sshd, node, python3, a disk tool) never prints `SKIP` and returns: it starts with `if !iyakki_testkit::require_or_skip("sshd", have_sshd) { return; }`, which FAILS the test unless `IYAKKI_ALLOW_SKIP=1` is set (never set by default or by the gate; a skip that is allowed prints `IYAKKI-SKIP`). Do not add a bare `SKIP` return.
- The helpers, the rules and the flake hunter are in `docs/development/FLAKY-TESTS.md`; the ratchet `flaky_pattern_ratchet` only lets the risky patterns shrink.

### Unit test practice: never leave a process behind, never wait a few seconds (owner 2026-12-09)
- A test that starts a process (a busy loop, a talker, a server, a k3s) owns it: stop it in the guard's `Drop`, not at the end of the test body, so a failed assert, a panic or a kill cannot leave it running. The `Tmp` guard in `crates/iyakki-agent/src/jobs.rs` shows it. On 2026-12-09 twenty orphaned `while :; do :; done` loops from old test runs had run for 3 to 5 days on the build host and pushed the load to 67.
- Give a test job a long enough life that it cannot end by itself (`sleep 600`, not `sleep 30`), or the test passes for the wrong reason.
- No `sleep` of seconds in a test. Wait for the state itself (`iyakki_testkit::wait_for_state`, `wait_for_file`, `wait_for_line`) with the shared budget, or inject a clock. A sleep of a few seconds slows every run and is still a guess on a loaded machine.
- Before a gate, and after one, `ps` the build host for stray test processes (`iyakki-jobs-*` folders, old `while :` shells); finish them by process id, never by a pattern that could match your own command.

## 7. Building, testing and pushing an image
1. Signed images need the Secure Boot key and certificate in `IYAKKI_SB_KEY` and `IYAKKI_SB_CERT` (kept outside the repo); an unsigned build is refused by a device that expects signed ones, so set them on every repack and lean-image build.
2. `dist/buildroot/nightly-push.sh -o PACKDIR --version V [--layers]` builds the program, repacks, makes the lean image and an update pack, boots it in QEMU through the real chain and prints the update commands. It never sends anything to a device. The version label must sort above the one on the device (a plain `1113a` looks older than `0.1.0-alpha.2`); the first push to a device must be an ordinary pack, not a layered one.
3. A lean boot volume keeps the RAM disk as `boot/initrd-lean` (stick layout) or `boot/initrd` (single-root layout); the loader's `boot.cfg` must name the file that exists. Check the pack's `boot.cfg` before sending it.
4. Images must not carry a builder's account name: `dist/buildroot/build.sh` sets neutral `KBUILD_BUILD_USER/HOST`; check a kernel image with `dist/release/image-identity-scan.sh`.
5. The in-house boot loader is a separate folder (`iyakki-boot`) with its own host and QEMU tests; changes to it are patches until its tests pass.

## 8. Real hardware (developer mode)
- On the device: Settings, Developer mode, On (off again after 4 hours; extend it). Pair once with `iyakki dev pair ADDRESS` and the one-time code and fingerprint the device shows (check that they match). The scopes a computer holds are chosen on the device.
- Look first, read-only: `iyakki dev info|status|ps|state|screenshot|logs --system|dmesg --grep X|kube get ...`. Drive the screen with `dev input click "LABEL"` (read `dev state` first; never type a secret). `dev shell` runs one command per approval, as a restricted user.
- `iyakki dev update PACKDIR` writes the new boot files and keeps "previous version" in the boot menu; `iyakki dev reboot` restarts. Always boot-test the image in QEMU first. Never write to an internal disk, and ask before restarting a machine somebody is using.
- A laptop with another system first in its boot order restarts into that system; the stick needs to be first in the firmware order (`iyakki startup-disk status|register|first|next|revert`), or picked in the firmware boot menu.
- `dist/hwtest/hwcheck.py --device NAME run ID...` runs the read-only recipes and writes PASS / FAIL / NEEDS-HUMAN with evidence outside the repository. A PASS lists what it did not cover: do not flip a whole row on a narrow observation.
- Record results honestly: a manual pass sets Manual to `passed <date> <machine>`; a failure becomes a KI entry. Hardware that cannot be reached stays "needed".

## 9. Working in parallel (lanes)
- One lane = one branch, one scope (a list of rows), one bundle. A lane implements, tests, updates its rows and KIs, runs the checks in section 5, commits and bundles; the integrator merges. Merge conflicts in `FEATURES.md` are resolved row by row (keep the receiving side, apply the incoming column changes and new rows), then the totals are regenerated and the ceiling file set to the actual partial count.
- Keep context small: do not read huge files whole; search, then read the part you need.
- Report exactly what was run, what passed, what was not verified, and which failures also occur on an unmodified checkout.

## 10. Quick start for a change
1. Read the row(s) in `FEATURES.md` and the plan docs named in their Notes. 2. Write the failing test, then the code. 3. Add the chat tool and its approval, reachability and routing entries. 4. Update the row, run the matrix script, add or fix the KI. 5. Run the checks in section 5. 6. Commit, bundle or push to the working remote, and say what you could not verify.

## 11. Machine-made test evidence (`./run.sh autotest`)

Test rises from runs, not from prose (docs/development/AUTOTEST.md). Scenarios live in `dist/autotest/scenarios/<ROW>.scn` (the dist/devtest format plus `row:`, `clause:`, `not-covered:`, `human:`, `feature-sha:` headers); evidence goes under `~/iyakki-work/autotest/` (never the repo) with one level per kind: qemu, browser, machine-NAME, human; never merge levels. Check a scenario with `./run.sh autotest --list` and `--dry-run`, run it with `--profile qemu --image BUILD_DIR --rows ID` (one run at a time, never while the gate runs). Then `python3 dist/features/migrate-impl-test.py --from-autotest DIR --image-commit SHA` (dry run; `--apply` writes). It raises Test only to 70, from two consecutive PASS runs on the image commit that cover every clause of the current Feature text; a non-empty `not-covered`, SKIP, BLOCKED, stale or flaky result raises nothing, and QEMU never sets 100 (switch off). Never edit a result by hand, never write `covered` for a clause the steps do not check, never put the evidence in the repo. A person's answers use the human schema (`dist/autotest/humanschema.py`).

## Test first

Every new feature and fix is test-driven: write the test, see it fail for the right reason, make it pass, refactor, and report both runs. The rule is in docs/development/TDD-RULE.md.

## Track every fix and test branch

Before the first commit of any fix, feature or test lane, add its line to `docs/development/BRANCH-TRACKER.md` (branch, what it holds, status, merge condition). The release gate runs `dist/release/branch-tracker.sh` and fails on an unmerged `alpha.17/*` or `release/*` branch with no line. A fix for something that used to work also gets a guard test in the normal layers (see the end of `docs/development/TDD-RULE.md`).

## 12. Things the lead keeps missing (read before a long session; owner request 2026-12-13)
Each line is a mistake that was made more than once in real sessions. Check this list before you start a lane, before a merge and before a gate.

**Running things**
1. Call the helper by its full path with the worktree directory first: `dist/buildhost/rcargo WORKTREE_DIR test -p CRATE ...` (it is not on PATH; a first argument that is not a worktree once copied `/` to the build host). Name the right package: the known-issues test is `cargo test -p iyakki-relcheck --test known_issues`; the matrix test is `cargo test -p iyakki-core --test feature_matrix`.
2. While a gate runs (`./run.sh release-green`, in the main checkout on the gate branch): no builds or tests on the AMD build host by anybody, no edits in the main checkout, no merge into the gate branch. Detach the integration worktree first (`git checkout --detach`), give every lane its own worktree from the gate commit, build lanes on the Mac hosts with `mcargo`, merge after the gate.
3. A long call goes to the background; answer the person first. Never wait with a chain of `sleep`; use an until-loop with a bound or a monitor.
4. Read what the gate reports with care: its first estimate ("about 40 h left") is from the first slow test program and means nothing; report it as an early estimate.

**Rows, known issues, merges**
5. Paths: `docs/development/BRANCH-TRACKER.md` (append only, read before write), `docs/development/partial-ceiling.txt`, `docs/development/KNOWN-ISSUES-FIXED.md`. A KI entry goes above the appendix marker with `Closes by` and `Row`.
6. Give every parallel lane its own KI number range (for example 9600 up for lane X, 9620 up for lane Y) and check the highest number on the integration branch before you merge. Four lanes once wrote KI-9541; renumber on the lane branch before the merge, not after.
7. A fixed KI is deleted from `KNOWN-ISSUES.md` and recorded in `KNOWN-ISSUES-FIXED.md`. A union-style merge brings the old open entry back: after every merge look for it and run the known-issues test on the merged tree.
8. After a scripted merge run `git status` for `UU` files even when no conflict marker is left, finish them and commit; then run `migrate-impl-test.py`, check `partial-ceiling.txt`, and run both checks on the merged tree.
9. Test only rises to what was run: fakes stop at 50, a real device run is 70. Never raise a row for something that was only read, and never say a cause is known when it is not: write "cause not known".
10. Rows that compare with a tile that no longer exists (the old VOICE and LAB tiles) cannot be run: say so, ask the owner once whether to park them, and keep every other lane busy meanwhile.
11. Repeat the owner's numbers exactly and check them against the script: gate trigger APPS Test 70, target 80, then 100. When the owner quotes a number that does not match the script, say what the script says.

**Devices**
12. Developer mode switches itself off after 4 hours; a device that answers ping with its dev port closed is a stuck or timed-out device, not a network fault. Ask for a photo and for the loading log (key `L` on the boot splash; it showed nothing once, KI-9650).
13. Root on a device: the dev shell is `nobody` (no mount, no dmesg of the kernel ring buffer beyond `dev dmesg`, no strace, no `stat` or `unshare` in busybox). A patch with a `post` step `{"do":"shell","cmd":"..."}` runs as root when applied: write the output to `/tmp/iyakki-dev/NAME.txt` with `chmod 644` and read it with `dev shell`. A patch needs at least one file op. At most 16 patches are active. Remove your own diagnostics patch afterwards.
14. A delta push needs the exact base file the device runs: pull it from the device (explicit `-o` path under `~/iyakki-work/LANE-run/`, never into the main checkout, then `git status` there) and build the core with `--no-default-features --features iyakki-core/device` (a default-feature build is 200 MB and is refused).
15. Check `dev state` (app, focus, which field is focused) before every input. A password typed into the user-name field is printed back by `dev state`. Type secrets only into the password field, from a file, in one shell substitution, and never print them.
16. A UI program that reports "not served over the UI socket" is the "everything through the core" rule: the core must serve the call (`served_*.rs`), not the UI. The fix is a new served facet with the consent and audit line, never a token handed to the UI. A program started from the UI must name the core program, not `current_exe()` of the UI.
17. A live core restart once hung the Lenovo: store the core as a patch `--next-boot` and `dev reboot`. A UI program can be pushed live (it signs the person out; sign in again).

**Shared services**
18. The lab model server (Lemonade, k3s on the AMD PC) hangs when a request makes it swap models (it evicts the model, kills the old process and stops answering, even the plain model list). Use one chat model and one picture model per run, send one request at a time, and begin with a keyed `GET /api/v1/models` that must answer within 10 seconds.
19. After an unattended package upgrade of the NVIDIA driver on the AMD PC the kernel module and the libraries differ and GPU pods fail ("Driver/library version mismatch"): a reboot fixes it. A reboot is blocked by the logged-in desktop session; forcing it (`systemctl reboot -i`) closes that session, so ask first. After a forced reboot Gitea's Postgres can sit in recovery: restart the Postgres pod, then the Gitea pod.
20. Never print, copy or store a key, token or password; a lane may type a key once into a device's own form, then removes the provider and the key again.

**People and time**
21. When a decision waits for the owner, do not leave machines idle: start the lanes that do not depend on it, in the same turn. Say what each idle machine is doing when asked.
22. Give an honest estimate with its risk ("2 to 4 hours, longer if the rows that need your hands stay open") and say what could not be done, instead of a date that depends on things the lane cannot control.

**Before you ask the owner for access, check what you already have (owner 2026-12-13: "like the one you asked for shell access")**
23. Root on a device: ask nobody; a dev patch with a `post` shell step runs as root (item 13). A lane once asked for "a root shell" on the MacBook Pro while the lead could read the same facts in one patch.
24. The build host and its login: `~/.config/iyakki/buildhosts.env` names `LINUX_BUILD_HOST=user@host` (not your own login name; ssh as another user is refused). The AMD PC runs k3s, Gitea and Lemonade; from that login `kubectl` works (the kubeconfig on your own computer may point at a dead address). Look there before asking where a service runs or asking for a restart.
25. Devices and their passwords: `~/.config/iyakki/dev/devices.json` lists the paired devices and addresses (a device that moved shows as "last seen" long ago: run `dev scan` or ping); the sign-in passwords of the test machines are files in the owner's home named in the memory notes: use them at the sign-in field only, never print them.
26. Services you were already told to use: a lab key in the owner's file (typed once into a device form), the Mac hosts (`MAC_BUILD_HOSTS`), the private store on the AMD PC. A standing go-ahead in the memory notes (restart, rewrite, deploy, hot patch on the named test machines) means do it and tell afterwards; ask only for what is outside it (a forced reboot that closes a logged-in desktop, deleting somebody's account, a push to GitHub).
27. A subagent report that says "I need X from the owner" gets one check by the lead first: is X already available through the dev client, the build host login, the patch root step, a file in the owner's home, or a stored patch? Only the real gaps go to the owner, as one short list with what you already tried.

**Evidence (owner 2026-12-13)**
28. Everything tested by hand is logged where the next person can repeat it: add the recipe (machine, image or core sha, dev client steps, what was seen, what was not covered, evidence path) to `docs/development/MANUAL-RUN-LOG-*.md` in the same commit as the row change, and write the `dist/autotest/scenarios/ROW.scn` that automates it. A Test number that rests on a prose sentence only is not enough for the next gate. Note: machine-level autotest results raise a row only to 100; the 70 step comes from two `qemu` or `browser` PASS runs on one image commit.
