# IYAKKI 0.1.0-alpha.16: release notes

*An OS for agents.* The release after [alpha.15](RELEASE-NOTES-0.1.0-alpha.15.md), cut on 2026-12-09. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

**Gate status, stated plainly:** the full release gate (run 8b8279c4, 2026-12-09, 6 h 12 min) was NOT green. The core layer was cut short: the `iyakki-agent` test program
stopped making progress and was ended by hand after 4 h 22 min; two of its tests (the live-restart test of `corehandle` and the real-Chrome tiles test) passed when run
alone and are listed in `dist/release/known-flaky.txt` (KI-6240, KI-6241, D-FLAKY-GUARD-2). The likely cause is a starved build host (KI-6243: twenty orphaned test loops had
used ten of sixteen cores for days). Two further tests failed in the apps layer and also failed alone; both are fixed in this release's commit and were run again on their
own, not in a new full gate: the served-facets check (the new phone facet is named quiet with its reason) and the touch test (its filter missed the percent-encoded
"Layouts:" line, a test bug). The image step did not run, so there is NO image built from this tag; images are staged by hand later. The next full gate runs on the alpha.17
line.

## What is in it

* **Updates from GitHub (off by default).** Settings can look at the signed GitHub release, show a notice, and update boot, core, SDK and apps in place, leaving the data volume alone (F-UPD-37..39; checked against the built-in manifest key, not tried against a live release).
* **Bluetooth phone: messages, calls and names for chat and flows.** One approval for numbers the person added to an allowed list; adding a number is a hard ask; a flow can send after one approval; audit lines hold no message text (F-NET-34..40; written and tested with fakes and scripted channels: NOT run against a real phone, KI-6093).
* **macOS window (experimental).** The window build and a staged macOS binary script; the alpha.15 release already carries the experimental binary.
* **Security.** A review of the third-party crates and a version bump of the vulnerable ones (wasmtime 51.0.1, serde_json, rustls, webpki, snow, tokio, url and others), an advisory gate with a dated ignore list, and the "Security check" section below in every release from now on.
* **Phone sign-in.** Silent phone connections are closed, kept sign-in follows the vault, every refused sign-in is audited with its reason (owner bug 39); Connect lists one row per device name (owner bug 38).
* **Desktop.** The view switch moved into the top bar as one chip next to the host switch (D-LAYOUT-TOPBAR-1); the SDK Calendar is the default.
* **Install.** The front page and the install guide now show `install.sh` as the easy way to write the stick.
* **Tests.** Test numbers rose on a number of rows (scripted and loopback tests run on a Mac; fakes-only rows stay at 50 at most). The Known limits page was re-checked against the real-run evidence.

## Known problems worth knowing

* The gate was not green (see above). The full gate has not been run on this exact tree.
* No image is attached to this release.
* A signed-in program could list another account's waiting browser download cards (host, file name, size): found by a test lane and fixed on the alpha.17 line (KI-6200); this alpha still has it.
* Bluetooth phone features, the GitHub update path and the macOS window have not been used on real hardware or a real release.
* The list in [KNOWN-ISSUES.md](../KNOWN-ISSUES.md) is the full truth; [FEATURES.md](../FEATURES.md) has every row.

## Security check

* Date: 2026-12-09. Tool: `cargo deny check advisories` on both lock files (`Cargo.lock`, `crates/iyakki-gui/Cargo.lock`); advisory database commit: 30e10ee 2026-12-09.
* workspace: 3 advisory id(s) reported, 0 yanked crate(s).
* crates/iyakki-gui: 11 advisory id(s) reported, 0 yanked crate(s).
* Not in the ignore list: 0. Every remaining advisory below is listed with its reason and the owner decision it waits for.

### Crates updated since v0.1.0-alpha.15

* aead 0.5.2 -> 0.5.2, 0.6.1
* aes 0.8.4 -> 0.8.4, 0.9.4
* aes-gcm 0.10.3 -> 0.10.3, 0.11.1
* blake2 0.10.6 -> 0.10.6, 0.11.0
* chacha20poly1305 0.10.1 -> 0.10.1, 0.11.0
* cipher 0.4.4 -> 0.4.4, 0.5.2
* cranelift-assembler-x64 0.136.2 -> 0.138.1
* cranelift-assembler-x64-meta 0.136.2 -> 0.138.1
* cranelift-bforest 0.136.2 -> 0.138.1
* cranelift-bitset 0.136.2 -> 0.138.1
* cranelift-codegen 0.136.2 -> 0.138.1
* cranelift-codegen-meta 0.136.2 -> 0.138.1
* cranelift-codegen-shared 0.136.2 -> 0.138.1
* cranelift-control 0.136.2 -> 0.138.1
* cranelift-entity 0.136.2 -> 0.138.1
* cranelift-frontend 0.136.2 -> 0.138.1
* cranelift-isle 0.136.2 -> 0.138.1
* cranelift-native 0.136.2 -> 0.138.1
* cranelift-srcgen 0.136.2 -> 0.138.1
* ctr 0.9.2 -> 0.10.1, 0.9.2
* ctutils 0.4.3 -> 0.4.4
* curve25519-dalek 4.1.3, 5.0.0 -> 5.1.0
* fiat-crypto 0.2.9, 0.3.0 -> 0.3.0
* form_urlencoded 1.2.2 -> 1.2.3
* ghash 0.5.1 -> 0.5.1, 0.6.0
* inout 0.1.4 -> 0.1.4, 0.2.6
* pin-project-lite 0.2.17 -> 0.2.19
* poly1305 0.8.0 -> 0.8.0, 0.9.1
* polyval 0.6.2 -> 0.6.2, 0.7.3
* pulley-interpreter 49.0.2 -> 51.0.1
* pulley-macros 49.0.2 -> 51.0.1
* rustls 0.23.45 -> 0.23.46
* rustls-webpki 0.103.15 -> 0.103.16
* serde 1.0.229 -> 1.0.230
* serde_core 1.0.229 -> 1.0.230
* serde_derive 1.0.229 -> 1.0.230
* serde_json 1.0.151 -> 1.0.157
* snow 0.10.0 -> 0.10.2
* tokio 1.53.2 -> 1.53.3
* universal-hash 0.5.1 -> 0.5.1, 0.6.1
* url 2.5.8 -> 2.5.9
* wasm-encoder 0.258.3, 0.261.0 -> 0.263.0, 0.264.0
* wasmparser 0.258.3, 0.261.0 -> 0.263.0, 0.264.0
* wasmprinter 0.258.3 -> 0.263.0
* wasmtime 49.0.2 -> 51.0.1
* wasmtime-environ 49.0.2 -> 51.0.1
* wasmtime-internal-component-util 49.0.2 -> 51.0.1
* wasmtime-internal-core 49.0.2 -> 51.0.1
* wasmtime-internal-cranelift 49.0.2 -> 51.0.1
* wasmtime-internal-fiber 49.0.2 -> 51.0.1
* wasmtime-internal-jit-debug 49.0.2 -> 51.0.1
* wasmtime-internal-jit-icache-coherence 49.0.2 -> 51.0.1
* wasmtime-internal-unwinder 49.0.2 -> 51.0.1
* wasmtime-internal-versioned-export-macros 49.0.2 -> 51.0.1
* wast 261.0.0 -> 264.0.0
* wat 1.261.0 -> 1.264.0
* webpki-roots 1.0.9 -> 1.0.10
* added: cpubits 0.1.1

### Advisories that remain (ignored for now, dated)

* RUSTSEC-2024-0436 (paste), listed 2026-12-09: paste 1.0.15 is unmaintained; a procedure macro used at build time only, under the netlink crates of the swarm (no run-time code). Owner decision needed: yes: whether to replace the libp2p set by our own mesh wire (Q-SECAUDIT-MESHWIRE-1209), which removes it
* RUSTSEC-2025-0141 (bincode), listed 2026-12-09: bincode is unmaintained (crates/iyakki-gui only, through the optional polars data feature of the desktop window; in no image). Owner decision needed: yes: drop the polars feature of the window
* RUSTSEC-2026-0192 (ttf-parser), listed 2026-12-09: ttf-parser 0.25.1 is unmaintained, no fix exists; it only reads the fonts we bundle, no outside font reaches it. Owner decision needed: yes: whether web fonts or person-chosen fonts are wanted (then an own parser, audit section 5.6)
* RUSTSEC-2026-0194 (quick-xml), listed 2026-12-09: quick-xml 0.39.4 (crates/iyakki-gui only): the latest object_store 0.13.2 still needs it; it comes in through polars (the optional data feature of the desktop window host program, in no image). Owner decision needed: yes: drop the polars feature of the window or wait for object_store
* RUSTSEC-2026-0195 (quick-xml), listed 2026-12-09: quick-xml 0.39.4 (crates/iyakki-gui only): same as RUSTSEC-2026-0194. Owner decision needed: yes: same decision
* RUSTSEC-2026-0206 (rustybuzz), listed 2026-12-09: rustybuzz 0.20.1 is unmaintained, no fix exists; it only shapes text with the fonts we bundle. Owner decision needed: yes: same decision as RUSTSEC-2026-0192
* RUSTSEC-2026-0370 (zvariant), listed 2026-12-09: zvariant is declared unmaintained (crates/iyakki-gui only, same as zbus_names). Owner decision needed: yes: same decision as RUSTSEC-2026-0371
* RUSTSEC-2026-0371 (zbus_names), listed 2026-12-09: zbus_names is declared unmaintained (crates/iyakki-gui only, the desktop window's D-Bus use; in no image). Owner decision needed: yes: whether the window keeps zbus
* RUSTSEC-2026-0372 (zvariant_derive), listed 2026-12-09: zvariant_derive is declared unmaintained (crates/iyakki-gui only, same as zbus_names). Owner decision needed: yes: same decision as RUSTSEC-2026-0371
* RUSTSEC-2026-0542 (humantime), listed 2026-12-09: humantime is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141
* RUSTSEC-2026-0543 (chrono), listed 2026-12-09: chrono is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141
* RUSTSEC-2026-0555 (chrono-tz), listed 2026-12-09: chrono-tz is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141
