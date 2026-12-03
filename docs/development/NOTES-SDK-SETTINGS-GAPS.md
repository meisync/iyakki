# Settings areas on the UI SDK: what is not written (2026-11-30)

Source: the Notes cells of the rows in FEATURES.md and the code in `settings_adapters/`, `iyakki-app-settings-{models,system,people}` and
`iyakki-app-settings-firewall-shares`. "Write" = done in this branch; "Stop" = needs a decision or a Linux/device run, left alone.

## F-SDK-460 (five areas, real ports)

* Git connection wizard and test (answers with the classic Settings sentence): Stop. A wizard is a new screen flow plus a network probe; design needed.
* Per-rule firewall packet counts: Stop. The engine trait has no counter to read; a new engine call is a core change.
* Firewall hint of the Developer page: Stop. A new line on a page; the row does not say how it reads.
* Card mixer rows and hardware-volume check of Sound: Stop. Need the real card; cannot be checked on a Mac and no fake shows the real rows.
* Keyboard scroll test: Stop. A new live test page that reads the keyboard; design and a device are needed.
* Media-server toggle untested at the adapter: WRITE. Test of `RealShares::media_set` (admin only, off says what it did, on without a server is an error).

## F-SDK-560 (Models panels)

* Auto-detect type of the provider form: Stop. It must probe an address from the core (a job, a spinner, a sentence on failure); the panel form has no such
  step and the probe is a core call that the UI/core split owns. Decision: where the probe runs and what it may reach.
* Check my models (NVIDIA): Stop. A new button and a result list; the port has no method for it.
* Omni collections of Lemonade (use all parts, install missing, undo): Stop. A new page area with an approval card; design needed.
* Nothing small is missing in the nine panels' tests: each panel has role, audit and approval tests, plus the finger/five-sizes tests.

## F-SDK-562 (Models shell adapters)

* The adapters write no audit line: by design (the panels audit); not a gap to fill. Leave.
* Auto-detect, Check my models and Omni are answered with the classic Settings sentence (same three items as above): Stop.
* Never run on a screen or a real Lemonade server: needs a device run; cannot be done here.

## F-SDK-524 (area `system`)

* Overview panel: Stop. The frozen panel trait gives a panel no way to read the others' summaries; a trait change touches every area.
* Time zone chosen by typing part of its name (no search list): Stop. A ListView chooser would change what a person sees.
* Battery page on a computer without a battery: shown with a sentence saying so; the row lists it as an open choice (hide or keep). Stop: a decision.
* Never drawn on a screen: Stop (device or QEMU run).

## F-SDK-525 (area `people`)

* Chat tools for Cloud access and for Announce: Stop. A chat tool with approvals is new behaviour and the tool names are for the owner to choose
  (KI row CHAT-REACHABILITY). Also would touch the tool lists checked by the golden tests.
* Never drawn on a screen: Stop.

## F-SDK-526 (real shell ports of `system` and `people`)

* Cloud mode uses `cloudmode::detect` and not the shell's stored decision: Stop. Which of the two wins is a decision.
* Overview stays classic: same as F-SDK-524.
* Not run on a real machine: Stop.

## What ran

The media-server test ran on a Mac: `mcargo test -p iyakki-apps --features testing --lib media_server_switch` (1 passed). Nothing here ran on Linux, on a device or on a screen.

## Lead decisions, 2026-12-01 (on the six points the agent stopped on)

1. Auto-detect of a provider: the probe runs in the core (a served call that takes words: an address the person typed), never from the screen, and it may reach only an address the account's network policy allows; part of the split-owned served files, so it is queued for its own lane, not done here.
2. The Overview panel keeps the classic page: the frozen panel trait does not change for one panel.
3. The time zone search list: queued as a `Picker` row; not written now.
4. The Battery page is hidden on a computer without a battery (the core already reports whether one exists): the next SDK lane does it with its test.
5. Chat tool names for Cloud access and Announce: the owner chooses them (KI row CHAT-REACHABILITY); nothing is written until then.
6. Cloud mode: `cloudmode::detect` (the core's own reading) wins; the shell's stored decision is only a cache of it.
7. Per-rule firewall packet counts: need an engine call; queued, not written now.
