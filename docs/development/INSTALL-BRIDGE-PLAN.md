# Install and startup bridge (plan)

Owner request 2026-12-17: every install (quick install, Store install, tool or agent install) and every start-up
goes through one common bridge in the core. The bridge shows progress at the top of the screen and keeps the
dependencies, so a start or an install runs in dependency-tree order.

## Rules it follows
- Everything through the core: apps and tiles never download, unpack or start things themselves; they ask the bridge.
- A chat tool for every action, with approvals (install asks, status is free).
- Never fail silently: each step ends in done, failed (with the words) or cancelled; the bar shows the failure until dismissed.
- Third-party tools (Claude Code, ffmpeg and so on) are still installed only on the person's own click; the bridge never starts one by itself.

## Parts
1. **Job model** (core): `InstallJob {id, title, kind: install|start, steps, state, percent, needs: [job ids]}`; one queue, jobs of one tree run in order, independent jobs may run side by side (limit 2 downloads).
2. **Dependency tree**: each package/app/service declares `needs` (other package ids). The bridge resolves the tree, refuses a cycle in words (same fold as the task graph F-IDE-34), installs or starts leaves first, and stops the dependents if a dependency fails.
3. **Progress at the top**: a strip beside the clock (generalising the job beside the clock, F-MEDIA-09): job title, step n of m, percent, cancel; several jobs collapse to "3 jobs". Tap opens the job list with the tree.
4. **Adopt the existing paths** one by one: Store install, optional packages (F-BROW-40), agent installs, ffmpeg/media tools, VPN downloads, start-up of services at sign-in.
5. **Chat tools**: `install_status` (free), `install_start` (asks), `install_cancel` (asks), `install_tree` (free).
6. **Audit**: every job and step logged with who asked.

## Order of work
1. Job model + tree resolver in the core with unit tests first (cycle, missing need, failed need, order).
2. Progress strip in the shell over the core's job events.
3. Move Store install, then optional packages, then agent/CLI installs, then start-up.
4. Real runs on a device for each moved path (Test 70/100 only for what ran).
