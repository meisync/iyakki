# Security audit of the third-party crates, December 2026

Date: 2026-12-09. Branch: `alpha.16/lane-secaudit` (from `release/alpha.16` at `9de0bc094`). Read-only audit: nothing was built, no dependency was changed.

Question (owner): are the outside crates the OS uses safe, and where one is dangerous, what would our own replacement be?

Short answer: the licences are clean and no crate looks planted or typosquatted, but four things in the locked versions are dangerous today and all four
have a cheap first fix (a version update). The release gate checks licences only; it does not check advisories, which is why these were not seen.
Two in-house replacements are worth doing after the updates: our own small mesh wire in place of the libp2p set (it brings 112 of the 281 shipped
outside crates) and our own MP3 decoder in the audio helper.

## 1. Summary table

Verdicts: **DANGEROUS** = a known flaw that our use can reach today. **WATCH** = no reachable flaw known, but a risk worth a queue row. **OK** = nothing found.

| Crate (locked version) | Where it is | Verdict | One-sentence reason | First fix | In-house plan |
|---|---|---|---|---|---|
| wasmtime 49.0.2 with cranelift 0.136.2 | core, UI program, store server | DANGEROUS | 39 advisories; the code-generation ones (RUSTSEC-2026-0634, -0637, -0379) let a hostile WASM module break out of the sandbox, and third-party tiles, agent tools and swarm peers hand us such modules | update to 51.0.1 or later (the 49 line has no fix for the December advisories) and pin the version (it is `"*"` today) | section 5.1: own interpreter for modules we did not build |
| serde_json 1.0.151 | every program, also stage 1 | DANGEROUS | RUSTSEC-2026-0650: a crafted text overflows the stack when parsed into a `Value`; we do that in 631 places and a stack overflow in the core stops the machine | update to 1.0.157 or later | none needed (section 5.2: a depth guard in front) |
| rustls 0.23.45, rustls-webpki 0.103.15, webpki-roots 1.0.9 | core, UI program, store server | DANGEROUS | RUSTSEC-2026-0382 and -0381: certificate paths through distrusted intermediates are accepted; RUSTSEC-2026-0349: a network attacker can switch off the post-quantum key exchange we offer first (F-PQ-01) | update to rustls 0.23.46, rustls-webpki 0.103.16, webpki-roots 1.0.10 | none (do not write our own TLS) |
| snow 0.10.0 (through libp2p-noise) | core, only when the swarm is on | DANGEROUS | RUSTSEC-2026-0626: an unauthenticated peer can break the handshake state (denial of service, possible leak of a sealed public key) | update to 0.10.2 | section 5.4: own mesh wire, which removes it |
| libp2p set (core, identity, swarm, tcp, noise, yamux, mdns, request-response) with tokio 1.53.2, hickory-proto 0.26.3, url 2.5.8, netlink crates, paste 1.0.15 | core, only for the swarm | WATCH | 112 outside crates for one feature; it carries four more advisories (tokio RUSTSEC-2026-0386 unsound, url RUSTSEC-2026-0592, ctutils RUSTSEC-2026-0385, paste RUSTSEC-2024-0436 unmaintained), none reachable by an attacker in our use | `cargo update` for tokio 1.53.3, url 2.5.9, ctutils 0.4.4 | section 5.4 |
| nanomp3 0.2.0, nanomp3-core 0.2.0 | core (radio, embedded media) | WATCH | young crate (first release 2025-08), one maintainer, decodes MP3 streams from the internet inside the core process; no unsafe code, so the risk is a panic or a hang, not memory corruption | none | section 5.5: MP3 in our own audio helper |
| ttf-parser 0.25.1, rustybuzz 0.20.1 | core, UI program, tiles | WATCH | both declared unmaintained (RUSTSEC-2026-0192, RUSTSEC-2026-0206); today they only read the fonts we bundle, so no outside input reaches them | none; keep the rule "bundled fonts only" as a test | section 5.6: only when web fonts or person-chosen fonts are wanted |
| fontdue 0.9.4, tiny-skia 0.11.4, png 0.17.16 | core, UI program, tiles | WATCH | small maintainer base, tiny-skia shares its author with the two unmaintained font crates; `png` decodes outside pictures in one place (`pdftools.rs`) instead of our own decoder | route that one call through `iyakki-picdecode` | none now |
| aws-lc-rs 1.18.2, aws-lc-sys 0.46.0 | core, UI program, store server | WATCH | no advisory, large vendor behind it, but it is 1,560 C and assembly files built with cmake and by far the biggest unsafe surface; needed for the post-quantum group | keep, follow its releases | none |
| ring 0.17.14 | core (sshfs, webcrypto), rcgen | WATCH | no advisory; a second crypto library (107 C and assembly files) next to aws-lc | move `iyakki-sshfs`, `iyakki-webcrypto` and rcgen to aws-lc-rs so one library is linked | none |
| curve25519-dalek 5.0.0 | core, UI program, store server, phone module | WATCH | RUSTSEC-2026-0620 (wrong results in the AVX-512 backend) is not reachable: no build sets `target-cpu=native` or the AVX-512 switch | update to 5.1.0 so a later build flag cannot switch it on | none |
| ruzstd 0.9.1 | core, tools | WATCH | no advisory; 39 unsafe uses; it reads update deltas, archives and cloud snapshots | keep; check every caller verifies the signature before it decompresses (not checked in this audit) | none |
| ureq 3.4.2, ureq-proto, httparse 1.10.1, utf8-zero 0.8.1 | core | OK | no advisory, maintained; the network scan switches certificate checks off on purpose (it only probes) | none | none |
| RustCrypto crates (aes, aes-gcm, chacha20, chacha20poly1305, poly1305, ctr, sha2, hmac, hkdf, blake2, argon2, ed25519-dalek, x25519-dalek, zeroize, subtle) | all programs | OK | no advisory for the locked versions apart from ctutils above; widely reviewed | none | none |
| rcgen 0.13.2, yasna 0.5.2, pem 3.0.6, time 0.3.55 | core | OK | they write certificates, they do not parse outside input | none | none |
| miniz_oxide 0.8.9 and 0.9.1, flate2, fdeflate, crc32fast | all programs | OK | no advisory; almost no unsafe code | none | none |
| serde 1.0.229, serde_derive, postcard 1.1.3, prost 0.14.4, cbor4ii 1.2.3 | core | OK | no advisory | none | prost and cbor4ii leave with the libp2p set |
| ICU and IDNA crates (idna 1.1.0, icu_* 2.3, zerovec, yoke) | core, only through `url` | OK | no advisory; they leave with the libp2p set | none | none |
| Build-time crates (cc, cmake, pkg-config, syn, quote, proc-macro2, 26 procedure macros, 36 build scripts) | build host only | OK | no build script downloads anything; two only call `git` to read a revision | none | none |
| Boot loader (`iyakki-boot`, 5 crates) | boot loader | OK | no outside crate at all | none | none |
| Desktop window workspace (`crates/iyakki-gui`, own lock file, 917 packages) | host program, not in any image | WATCH | 65 advisories, 9 of them only there (quick-xml 0.39.4, zstd 0.13.3, zstd-safe 7.3.0, zstd-sys, bincode, chrono, chrono-tz, humantime, zbus crates) and two yanked versions (async-executor, clipboard-win) | `cargo update` in that workspace; drop the optional data feature (polars) if it is not used | none |
| The gate itself | release gate | WATCH | `alpha-check.sh` runs `cargo deny check licenses` only; `deny.toml` has no advisory rules, so 57 advisory errors pass the gate | add `cargo deny check advisories` to the gate with a dated ignore list | none |

Everything not named in the table (about 200 small helper crates such as `bitflags`, `smallvec`, `hashbrown`, `memchr`, `log`, `libc`, `rustix`, `bytes`,
`futures-*`, `thiserror`, `once_cell`) is **OK**: no advisory for the locked version, permissive licence, no build-time network access. The full list is in the appendix.

## 2. What was looked at

Lock files: two. `Cargo.lock` (the workspace: 228 of our crates, 369 outside crate versions) and `crates/iyakki-gui/Cargo.lock` (the desktop window,
a separate workspace, 917 packages). The boot loader (`iyakki-boot`, a submodule at `48666a95`) has its own lock file with 5 crates, all ours.
`dist/autotest/fixtures/mutfix` is a test fixture with no lock file.

How the split was made: `cargo tree --offline --locked` for each program the image build compiles (`dist/buildroot/build.sh`):
`iyakki-core --no-default-features --features iyakki-core/device`, `iyakki-ui-bin --features socket-shell`, `iyakki-store-server`, `iyakki-audiodec`,
`iyakki-stage1`, all for `x86_64-unknown-linux-musl`, with normal edges only; then the whole workspace for all targets with build edges.

| Group | Outside crate versions |
|---|---|
| Linked into the image's programs | 281 (core 281, UI program 167, store server 169, stage 1: 7 linked plus 5 build-time, audio helper 0) |
| Linked only on other targets or into host tools (Windows, macOS, Android, WASI, browser) | 60 |
| Build time only (build scripts, generators) | 19 |
| In the lock file but never built | 9 |
| Tests only | 0 (every dev-dependency is also a normal dependency somewhere) |

Our crates name only 44 outside crates directly. The other 325 come in behind them. The three biggest sources: the swarm (`iyakki-swarm`, libp2p: 214 in
its closure, 112 of them used by nothing else), the WASM sandbox (`iyakki-wasm`, `iyakki-js`: about 80) and TLS with the HTTP client (`iyakki-proxy`: about 100).

WASM modules we build ourselves (phone module, browser client engine, SDK tiles) link a small subset of the same crates: serde, serde_json, sha2,
ed25519-dalek, curve25519-dalek, miniz_oxide, fontdue, rustybuzz, ttf-parser, tiny-skia, png. `iyakki-edit-wasm` and `iyakki-tile-example` link none.

The dependency ratchet (`crates/iyakki-core/tests/dependency_ratchet.rs`) holds rules between our own crates, and one rule about outside crates: the
phone crates may name only `sha2` and `ed25519-dalek`. There is no allowed list for outside crates in general; `deny.toml` (licences, sources) is the only one.

Advisories: `cargo deny check advisories` (cargo-deny 0.20.2) against the RustSec database at commit `94bf588e` of 2026-12-09, for both lock files.
Result: workspace 57 errors (56 advisory ids, one crate counted in two versions), no yanked version; desktop window workspace 65 advisory ids and 2 yanked versions.

## 3. Advisories for the locked versions (workspace lock file)

| Advisory | Crate | Kind | Fixed in | Can our use reach it? |
|---|---|---|---|---|
| RUSTSEC-2026-0634 (CVSS 9.8) | wasmtime 49.0.2 | Cranelift spill-slot offsets wrap in very large frames | 48.0.11, 50.0.4, 51.0.1 | Yes: any module we did not build (third-party tile, agent tool, swarm task) |
| RUSTSEC-2026-0637 (CVSS 9.8) | wasmtime 49.0.2 | Cranelift jump offsets overflow | 48.0.11, 50.0.4, 51.0.1 | Yes, same |
| RUSTSEC-2026-0379 (CVSS 9.9) | wasmtime 49.0.2 | wrong jump target for a large `br_table` on aarch64 | 49.0.4 | Yes on the ARM boards (Pi 5, KV260); not on x86_64 |
| RUSTSEC-2026-0639 (CVSS 7.5) | wasmtime 49.0.2 | bulk memory operations lack Spectre guards | 48.0.11, 50.0.4, 51.0.1 | Yes |
| RUSTSEC-2026-0638 (CVSS 7.5) | wasmtime 49.0.2 | run time far above the fuel budget | 48.0.11, 50.0.4, 51.0.1 | Yes: `iyakki-wasm` limits guests by fuel |
| RUSTSEC-2026-0642, -0359, -0567, -0570 | wasmtime 49.0.2 | stack overflow, aborts in builds without the `threads` or `gc` feature (ours) | 49.0.3 to 51.0.1 | Likely: we build without `threads` and `gc`; an abort in the core stops the machine. The upstream texts could not be read, so "likely" is from the titles |
| 30 more: RUSTSEC-2026-0353 to -0358, -0360 to -0364, -0378, -0422 to -0424, -0566, -0568, -0569, -0571 to -0573, -0633, -0635, -0636, -0640, -0641, -0643, -0646 to -0648 | wasmtime 49.0.2 | component model, async calls, WASI, garbage-collected types, call hooks | 49.0.3 to 51.0.1 | No as far as the titles tell: we use core modules only, no component model, no WASI crate, no async calls |
| RUSTSEC-2026-0650 | serde_json 1.0.151 | stack overflow when parsing a `Value` from crafted text | 1.0.157 | Yes: 631 places parse outside text into a `Value` |
| RUSTSEC-2026-0649, -0659 | serde_json 1.0.151 | `RawValue` from a map skips validation; bad error text for a `bool` map key | 1.0.157, 1.0.156 | No: we never use `RawValue`; no map with a `bool` key was looked for |
| RUSTSEC-2026-0382 | rustls-webpki 0.103.15 | may accept paths through distrusted intermediates | 0.103.16 | Yes: every outgoing HTTPS call that uses the public roots |
| RUSTSEC-2026-0381 | webpki-roots 1.0.9 | root list still holds the root of those intermediates | 1.0.10 | Yes, same |
| RUSTSEC-2026-0349 (CVSS 3.7) | rustls 0.23.45 | an unauthenticated ServerHello makes later connections classical only | 0.23.46 | Yes: `iyakki-tlsprov` offers the hybrid group first and resumption is on |
| RUSTSEC-2026-0346, -0347, -0348 | rustls 0.23.45 | secrets in `Debug` output; data sent after ECH rejection; Brotli certificate decompression | 0.23.46 | No: we do not print session values, do not use ECH, and the `brotli` feature is off |
| RUSTSEC-2026-0626 (CVSS 4.8) | snow 0.10.0 | handshake rollback leaves the cipher state changed | 0.10.2 | Yes when the swarm is on (`iyakki serve --swarm`, as in `dist/k3s-manifest.yaml`); not on a desktop image that does not start it |
| RUSTSEC-2026-0386 | tokio 1.53.2 | `AsyncFd::new` is unsound (I/O safety) | 1.53.3 | No: we do not call it; the netlink crates do, with descriptors they own |
| RUSTSEC-2026-0592 | url 2.5.8 | stack overflow in `Url::origin()` for nested `blob:` addresses | 2.5.9 | No: nothing of ours calls it; `url` is only inside libp2p and hickory |
| RUSTSEC-2026-0385 | ctutils 0.4.3 | comparisons meant to be constant time may branch | 0.4.4 | Unclear: it sits under `digest` 0.11 (hmac, sha2, curve25519-dalek); a timing leak needs a local or very precise observer |
| RUSTSEC-2026-0620 | curve25519-dalek 5.0.0 (and 4.1.3, not linked on Linux) | wrong results in the AVX-512 backend | 5.1.0 | No: that backend needs a build flag we do not set |
| RUSTSEC-2024-0436 | paste 1.0.15 | unmaintained (procedure macro) | none | No: build time only, under the netlink crates |
| RUSTSEC-2026-0192 | ttf-parser 0.25.1 | unmaintained | none | Not today: bundled fonts only |
| RUSTSEC-2026-0206 | rustybuzz 0.20.1 | unmaintained | none | Not today: bundled fonts only |

## 4. Review beyond the advisories

**Licences.** Every one of the 369 outside crate versions has a permissive licence expression (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, 0BSD,
Unlicense, CDLA-Permissive-2.0 for the root list). No GPL or AGPL is linked. `r-efi` offers LGPL as a third choice next to MIT and Apache-2.0; we take
MIT or Apache-2.0, and it is not in the Linux image programs. The existing licence gate covers this.

**Sources.** All crates come from crates.io (`deny.toml` refuses other registries and git sources). No yanked version in the workspace lock file.

**Build-time code.** 36 shipped crates have a build script and 26 crates are procedure macros. Every `build.rs` was searched for downloads (`curl`,
`wget`, HTTP clients, sockets): none. `cranelift-codegen` and `wasm-bindgen-shared` run `git` to read a revision, nothing else. `aws-lc-sys` and `ring`
compile C and assembly with `cc` and `cmake` from the files in the crate. The build scripts were searched, not read line by line.

**Unsafe code.** 103 of the 281 shipped crates have none. The most: aws-lc-sys (bindings to C, 11,240 uses), linux-raw-sys (generated kernel
bindings), wasmtime (1,796), rustix (1,651), tokio (1,078), nix (906), libc. Among the crates that parse outside input: serde_json 16, httparse 75,
ruzstd 39, flate2 37, fontdue 32, rustybuzz 25, idna 17, postcard 12, prost 13, png 0, miniz_oxide 3, rustls 5, rustls-webpki 0, snow 0, yamux 0,
hickory-proto 2, cbor4ii 0, nanomp3 0, wasmparser 0.

**Names and maintainers.** No name looks like a typo of a known crate. The unusual names were looked up on the public registry: `zmij` (number
formatting behind serde_json, same author as serde, 800 million downloads), `utf8-zero` (from the author of ureq, created 2026-02), `match-lookup`,
`base256emoji`, `const-str` (tiny helpers behind `multibase`, in the libp2p set), `cmov` and `ctutils` (RustCrypto), `core_maths`, `strict-num`
(behind the font and drawing crates), `cbor4ii`, `futures-bounded`, `memfd`. All have millions of downloads except **nanomp3** and **nanomp3-core**
(144,000 and 113,000 downloads, first release 2025-08, one maintainer, a pure-Rust port of a C decoder). Changes of ownership were not checked: the
registry shows today's owners, not their history.

**By area.**

* TLS and HTTP: rustls on aws-lc-rs through our one provider crate, ureq as the client, httparse underneath. Good choices; the flaws are the three advisories above. `iyakki-sshfs` and `iyakki-webcrypto` use `ring` directly, so two crypto libraries are linked.
* WASM run time: wasmtime with Cranelift. The JavaScript engine (QuickJS built to WASM by us) is a module we trust; `iyakki-wasm` runs modules we do not (tiles from stores, agent tools, tasks from swarm peers). The version requirement is `"*"`, so any `cargo update` may jump a major version, and the lock file is the only pin.
* Network protocols: the libp2p set parses packets from the local network before any authentication (mDNS through hickory-proto, multistream-select, the Noise handshake through snow, yamux frames). It runs only when the swarm is switched on.
* Compression and archives: miniz_oxide and ruzstd, both pure Rust. Our own `iyakki-archive` and `iyakki-bindelta` sit on top.
* Pictures, fonts, sound: pictures go through our own `iyakki-picdecode` except one call that uses `png` through tiny-skia. Fonts are only the bundled ones (`expect("bundled font is valid")` at the three load sites; no page font is handed to these crates). MP3 is decoded by nanomp3 inside the core; Vorbis, Opus and FLAC by our own helper `iyakki-audiodec`, which has no outside crate.
* Data formats: serde_json everywhere; postcard between our own programs; prost and cbor4ii only inside libp2p. No TOML or YAML crate is linked.
* SSH: ours (`iyakki-sshfs`) on RustCrypto primitives and ring.
* Privileges and sandboxing: no outside crate does this for us; `rustix`, `nix` and `libc` are thin system-call layers.

## 5. Plans for the DANGEROUS findings and the cheap WATCH fixes

Nothing below was written. Sizes are estimates.

### 5.1 wasmtime (KI-6076, queue row Q-SECAUDIT-WASMTIME-1209)

Step 1, now: set `wasmtime = "51"` in the root `Cargo.toml` (no more `"*"`), `cargo update -p wasmtime` to 51.0.1 or later, run the `iyakki-wasm`,
`iyakki-js` and `iyakki-tile-host` tests, and check that the compiled modules `iyakki-js` keeps on disk are thrown away after the engine changes (not verified in this audit).

Step 2, in-house: a small interpreter crate, `iyakki-wasm-interp`, used for every module we did not build ourselves. A hostile module then never
reaches a code generator, which is where the three worst advisories are. What it does: decode and validate core WebAssembly (the 1.0 set plus bulk
memory, sign extension, multi-value, saturating conversions; no threads, no garbage-collected types, no component model, no SIMD at first), run it
on a value stack with a fuel count per instruction, a memory cap, a call-depth cap, and the same `iyakki` import module as today. No unsafe code.
wasmtime stays for our own QuickJS module, where speed matters and the module is ours. Size: about 6,000 to 8,000 lines with the validator. Tests:
the official WebAssembly specification test suite for the chosen feature set (run from `.wast` files), every test of `iyakki-wasm::tests` and
`iyakki-tile-host` run against both engines, hostile-input tests (truncated, over-deep, huge locals, huge `br_table`). Rows: F-WASM-01, F-WASM-08,
F-WASM-09, F-NET-03; a new row for the interpreter when the lane starts. Cost: third-party tiles run slower (interpreted); measure on the example tile first.

### 5.2 serde_json (KI-6077, Q-SECAUDIT-UPDATES-1209)

`cargo update -p serde_json` to 1.0.157 or later. No replacement: serde_json is the best-kept crate in the tree. Cheap extra guard, about 80 lines
in a shared crate: a function that scans a text for nesting depth and length before it is parsed, used at the doors that take JSON from the network
before sign-in (web service, phone link, store server, swarm), with tests for deep arrays, deep objects and the advisory's own payload. Rows: none (a hardening).

### 5.3 TLS crates (KI-6078, Q-SECAUDIT-UPDATES-1209)

`cargo update -p rustls -p rustls-webpki -p webpki-roots` to 0.23.46, 0.103.16 and 1.0.10. Then the tests of `iyakki-tlsprov`, `iyakki-proxy`,
`iyakki-link`, `iyakki-relay`. No replacement: we do not write our own TLS. Row: F-PQ-01 (its claim holds again after the update).

### 5.4 snow and the libp2p set (KI-6079, Q-SECAUDIT-UPDATES-1209 then Q-SECAUDIT-MESHWIRE-1209)

Step 1, now: `cargo update -p snow` to 0.10.2, and tokio, url, ctutils with it.

Step 2, in-house: replace the eight libp2p crates with our own `iyakki-meshwire`. The swarm needs four things: find peers on the local network,
make an authenticated encrypted connection, send a request and get an answer, and know who the peer is. What the crate does: (a) mDNS announce and
browse for one service name, with a strict bounded parser (about 500 lines); (b) a Noise XX handshake over TCP with the peer's Ed25519 key, built on
the x25519, ChaCha20-Poly1305 and BLAKE2 crates we already link for `iyakki-wg-engine` (about 500 lines; the WireGuard engine already has a Noise
handshake of ours to share code with); (c) length-prefixed request and answer frames with size and time limits, one request per connection or a
simple stream id, encoded with postcard (about 400 lines); (d) blocking threads like the rest of the core, so tokio leaves too. Size: about 1,500
to 2,000 lines. It removes 112 outside crates (40 % of what the image links), among them snow, tokio, hickory-proto, url with the ICU crates, the
netlink crates, paste, prost, cbor4ii and yamux, and five of the advisories above. It is not wire compatible with libp2p; the swarm only talks to
other IYAKKI machines, so both ends change together (a version byte in the first frame). Tests: the existing `iyakki-swarm::tests` unchanged on
top of it, Noise test vectors, hostile mDNS packets and frames (truncated, oversized, loops in name compression), two processes on loopback.
Rows: F-NET-03, F-NET-04, F-APPS-04 (store mirrors through the swarm).

### 5.5 nanomp3 (WATCH, Q-SECAUDIT-MP3-1209)

Add an MP3 (MPEG-1 and MPEG-2 layer III) decoder to `iyakki-audiodec`, which already decodes Vorbis, Opus and FLAC with no outside crate and runs
as a separate helper program, so a bad stream cannot take the core down. The core's `embedmedia.rs` and the radio then send MP3 to the helper like
the other formats and `nanomp3` leaves the tree. Size: about 2,500 lines (header and side information, Huffman tables, requantisation, stereo
modes, the inverse transform and the synthesis filter). The Huffman and scale-factor band tables must be copied from the standard or from a
source with a permissive licence, not written from memory (the helper's AAC code notes the same limit). Tests: the public conformance bit streams compared sample by sample within the standard's
tolerance, hostile-input tests (cut frames, wrong sizes, free format), the existing radio and embedded-media tests. Rows: F-RADIO-01, F-RADIO-02, F-MOB-02.

### 5.6 Fonts (WATCH, no queue row yet)

ttf-parser and rustybuzz are unmaintained but only ever see our bundled fonts. Cheap fix now: a test that fails when a font is loaded from
anything but the bundled bytes (a ratchet like the others), so nobody wires page fonts or person-chosen fonts into them by accident. Our own font
reader and shaper would be large (a table parser of about 3,000 lines is reasonable; a shaper for every script is not), so the plan is to write it
only when outside fonts are wanted, and then first for Latin, Greek and Cyrillic (English-first fonts, as decided).

### 5.7 The gate (WATCH, Q-SECAUDIT-GATE-1209)

Add an `[advisories]` section to both `deny.toml` files and a `cargo deny check advisories` line to `dist/release/alpha-check.sh` next to the
licence line. Advisories judged not reachable go on an ignore list in `deny.toml`, each with the reason and a date to look again. The database is
fetched from the network, so the gate step needs a cached copy for offline runs and must say SKIP loudly, never PASS, when it has none.

### 5.8 Other cheap fixes (Q-SECAUDIT-UPDATES-1209)

* `cargo update -p curve25519-dalek` to 5.1.0.
* Send the PNG decode in `crates/iyakki-agent/src/pdftools.rs` through `iyakki-picdecode` like every other picture.
* Move `iyakki-sshfs`, `iyakki-webcrypto` and the rcgen feature from `ring` to aws-lc-rs so only one crypto library is linked.
* `cargo update` in `crates/iyakki-gui` (quick-xml, zstd, the two yanked versions).

## 6. What could not be checked

* The upstream advisory texts for wasmtime (the RustSec entries only point to them and they could not be fetched): which of the 39 need a feature we do not use was judged from the titles and our feature list.
* Whether a patched version builds and passes our tests: nothing was built or updated (the build host was busy with a gate).
* The history of crate ownership and of maintainers' accounts; only today's public registry record was read, for 14 crates.
* The source of the 369 crates line by line. Unsafe use was counted, build scripts were searched for network access, and usage in our code was read for the crates in the table.
* The C and assembly code inside aws-lc-sys and ring.
* The aarch64 images' exact closures (the x86_64 musl closure was used; the same crates are expected).
* Whether every caller of ruzstd verifies a signature before it decompresses.
* The packages of the base system (kernel, BusyBox, the web image's WebKit and OpenSSL): this audit covers Rust crates only.
* The desktop window workspace beyond its advisory list.

## Appendix: the inventory

### A1. Linked into the programs of the image (281)

These are in the normal (not build, not test) dependency closure of `iyakki` (feature set `device`, target `x86_64-unknown-linux-musl`), `iyakki-ui`, `iyakki-store-server` or `iyakki-stage1`. `*` = has a build script, `^` = procedure macro (runs at build time, not linked).
adler2 2.0.1, aead 0.5.2, aes 0.8.4, aes-gcm 0.10.3, allocator-api2 0.2.21, anyhow 1.0.104*, arbitrary 1.4.2, argon2 0.5.3, arrayref 0.3.9, arrayvec 0.7.8, async-trait 0.1.92^, asynchronous-codec 0.7.0, aws-lc-rs 1.18.2*, aws-lc-sys 0.46.0*, base-x 0.2.11, base256emoji 1.0.2, base45 3.2.0, base64 0.22.1, base64 0.23.1, base64ct 1.8.3, bitflags 1.3.2, bitflags 2.13.2, blake2 0.10.6, block-buffer 0.10.4, block-buffer 0.12.1, bs58 0.5.1, bumpalo 3.20.3, bytemuck 1.25.2, byteorder 1.5.0, bytes 1.12.1, cbor4ii 1.2.3, cfg-if 1.0.5, chacha20 0.10.2, chacha20 0.9.1, chacha20poly1305 0.10.1, cipher 0.4.4, cmov 0.5.4, cobs 0.3.0, const-oid 0.10.2, const-str 0.4.3, core_maths 0.1.1, cpufeatures 0.2.17, cpufeatures 0.3.1, cranelift-assembler-x64 0.136.2*, cranelift-bforest 0.136.2, cranelift-bitset 0.136.2, cranelift-codegen 0.136.2*, cranelift-codegen-shared 0.136.2, cranelift-control 0.136.2, cranelift-entity 0.136.2, cranelift-frontend 0.136.2, cranelift-native 0.136.2, crc32fast 1.5.2*, critical-section 1.2.0, crypto-common 0.1.7, crypto-common 0.2.2, ctr 0.9.2, ctutils 0.4.3, curve25519-dalek 5.0.0*, curve25519-dalek-derive 0.1.1^, data-encoding 2.11.1, data-encoding-macro 0.1.21, data-encoding-macro-internal 0.1.19^, deranged 0.5.8, digest 0.10.7, digest 0.11.3, displaydoc 0.2.7^, ed25519 3.0.0, ed25519-dalek 3.0.0, either 1.18.0, equivalent 1.0.2, fdeflate 0.3.7, flate2 1.1.10, fnv 1.0.7, foldhash 0.1.5, foldhash 0.2.0, fontdue 0.9.4, form_urlencoded 1.2.2, futures 0.3.34, futures-bounded 0.3.0, futures-channel 0.3.34, futures-core 0.3.34, futures-executor 0.3.34, futures-io 0.3.34, futures-macro 0.3.34^, futures-sink 0.3.34, futures-task 0.3.34, futures-timer 3.0.3, futures-util 0.3.34, generic-array 0.14.7*, getrandom 0.2.17, getrandom 0.3.4*, getrandom 0.4.3*, ghash 0.5.1, gimli 0.33.0, hashbrown 0.15.5, hashbrown 0.16.1, hashbrown 0.17.1, hashlink 0.12.2, heck 0.5.0, hickory-proto 0.26.3, hkdf 0.13.0, hmac 0.13.0, http 1.5.0, httparse 1.10.1*, hybrid-array 0.4.15, icu_collections 2.3.0, icu_locale_core 2.3.0, icu_normalizer 2.3.0, icu_normalizer_data 2.3.0*, icu_properties 2.3.0, icu_properties_data 2.3.0*, icu_provider 2.3.1, idna 1.1.0, idna_adapter 1.2.2, if-watch 3.2.2, indexmap 2.14.2, inout 0.1.4, ipnet 2.12.2, itertools 0.14.0, itoa 1.0.18, leb128fmt 0.1.0, libc 0.2.190*, libm 0.2.16*, libp2p-core 0.44.0, libp2p-identity 0.3.0, libp2p-mdns 0.49.0, libp2p-noise 0.47.0, libp2p-request-response 0.30.0, libp2p-swarm 0.48.0, libp2p-swarm-derive 0.36.0^, libp2p-tcp 0.45.0, libp2p-yamux 0.48.0, linux-raw-sys 0.12.1, litemap 0.8.3, lock_api 0.4.14, log 0.4.34, match-lookup 0.1.3^, memchr 2.8.3, memfd 0.6.6, miniz_oxide 0.8.9, miniz_oxide 0.9.1, mio 1.2.4, multiaddr 0.19.1, multibase 0.9.3, multihash 0.19.5, multistream-select 0.14.0, nanomp3 0.2.0, nanomp3-core 0.2.0, netlink-packet-core 0.8.2, netlink-packet-route 0.28.0, netlink-proto 0.12.2, netlink-sys 0.8.8, nix 0.30.1*, nohash-hasher 0.2.0, num-conv 0.2.2, object 0.40.0, once_cell 1.21.4, opaque-debug 0.3.1, parking_lot 0.12.5, parking_lot_core 0.9.12*, password-hash 0.5.0, paste 1.0.15*^, pem 3.0.6, percent-encoding 2.3.2, pin-project 1.1.13, pin-project-internal 1.1.13^, pin-project-lite 0.2.17, png 0.17.16, poly1305 0.8.0, polyval 0.6.2, portable-atomic 1.15.0*, postcard 1.1.3, potential_utf 0.1.6, powerfmt 0.2.1, proc-macro2 1.0.107*, prost 0.14.4, prost-derive 0.14.4^, pulley-interpreter 49.0.2, pulley-macros 49.0.2^, quote 1.0.47*, rand 0.10.3, rand_core 0.10.1, rand_core 0.6.4, rcgen 0.13.2, regalloc2 0.15.2, ring 0.17.14*, rtnetlink 0.20.0, rustc-hash 2.1.3, rustix 1.1.5*, rustls 0.23.45*, rustls-pki-types 1.15.1, rustls-webpki 0.103.15, rustybuzz 0.20.1, ruzstd 0.9.1, rw-stream-sink 0.5.0, scopeguard 1.2.0, semver 1.0.28, serde 1.0.229*, serde_core 1.0.229*, serde_derive 1.0.229^, serde_json 1.0.151*, sha2 0.10.9, sha2 0.11.0, signature 3.0.0, simd-adler32 0.3.10, slab 0.4.12, smallvec 1.16.2, snow 0.10.0*, socket2 0.6.5, stable_deref_trait 1.2.1, static_assertions 1.1.0, strict-num 0.1.1, subtle 2.6.1, syn 2.0.119, syn 3.0.6, synstructure 0.14.0, target-lexicon 0.13.5*, termcolor 1.4.1, thiserror 1.0.69*, thiserror 2.0.21*, thiserror-impl 1.0.69^, thiserror-impl 2.0.21^, time 0.3.55, time-core 0.1.9, tiny-skia 0.11.4, tiny-skia-path 0.11.4, tinystr 0.8.4, tinyvec 1.13.3, tokio 1.53.2, tokio-macros 2.7.2^, tracing 0.1.44, tracing-attributes 0.1.31^, tracing-core 0.1.36, ttf-parser 0.25.1, twox-hash 2.1.5, typenum 1.20.1, unicode-bidi 0.3.18, unicode-bidi-mirroring 0.4.0, unicode-ccc 0.4.0, unicode-ident 1.0.26, unicode-properties 0.1.4, unicode-script 0.5.8, unicode-width 0.2.2, universal-hash 0.5.1, unsigned-varint 0.8.0, untrusted 0.9.0, ureq 3.4.2, ureq-proto 0.6.4, url 2.5.8, utf8-zero 0.8.1, utf8_iter 1.0.4, wasm-encoder 0.258.3, wasm-encoder 0.261.0, wasmparser 0.258.3, wasmprinter 0.258.3, wasmtime 49.0.2*, wasmtime-environ 49.0.2, wasmtime-internal-component-util 49.0.2, wasmtime-internal-core 49.0.2*, wasmtime-internal-cranelift 49.0.2*, wasmtime-internal-jit-icache-coherence 49.0.2, wasmtime-internal-unwinder 49.0.2*, wasmtime-internal-versioned-export-macros 49.0.2^, wast 261.0.0, wat 1.261.0, web-time 1.1.0, webpki-roots 1.0.9, writeable 0.6.4, x25519-dalek 3.0.0, yamux 0.14.1, yasna 0.5.2, yoke 0.8.3, yoke-derive 0.8.4^, zerofrom 0.1.8, zerofrom-derive 0.1.8^, zeroize 1.9.0, zerotrie 0.2.5, zerovec 0.11.8, zerovec-derive 0.11.6^, zmij 1.0.23*
### A2. Linked only on other targets or in tools (60)

Named by the lock file for Windows, macOS, Android, WASI or the browser target, or linked only into host tools. Not in the Linux image programs.
async-io 2.6.0*, combine 4.6.8, concurrent-queue 2.5.0, core-foundation 0.9.4, core-foundation-sys 0.8.7, crossbeam-utils 0.8.23*, curve25519-dalek 4.1.3*, errno 0.3.14, fiat-crypto 0.2.9, fiat-crypto 0.3.0, futures-lite 2.6.1, hermit-abi 0.5.3, if-addrs 0.15.0, jni 0.22.4*, jni-macros 0.22.4*^, jni-sys 0.4.1, jni-sys-macros 0.4.1^, js-sys 0.3.85, mach2 0.6.0, parking 2.2.1, polling 3.11.0, r-efi 5.3.0, r-efi 6.0.0, redox_syscall 0.5.18, simd_cesu8 1.2.0, simdutf8 0.1.5, system-configuration 0.7.0, system-configuration-sys 0.6.0*, wasi 0.11.1+wasi-snapshot-preview1, wasip2 1.0.4+wasi-0.2.12, wasm-bindgen 0.2.108*, wasm-bindgen-futures 0.4.58, wasm-bindgen-macro 0.2.108^, wasm-bindgen-macro-support 0.2.108, wasm-bindgen-shared 0.2.108*, web-sys 0.3.85, winapi-util 0.1.11, windows 0.62.2, windows-collections 0.3.2, windows-core 0.62.2, windows-future 0.3.2, windows-implement 0.60.2^, windows-interface 0.59.3^, windows-link 0.2.1, windows-numerics 0.3.1, windows-result 0.4.1, windows-strings 0.5.1, windows-sys 0.52.0, windows-sys 0.61.2, windows-targets 0.52.6, windows-threading 0.2.1, windows_aarch64_gnullvm 0.52.6*, windows_aarch64_msvc 0.52.6*, windows_i686_gnu 0.52.6*, windows_i686_gnullvm 0.52.6*, windows_i686_msvc 0.52.6*, windows_x86_64_gnu 0.52.6*, windows_x86_64_gnullvm 0.52.6*, windows_x86_64_msvc 0.52.6*, wit-bindgen 0.57.1*
### A3. Build time only (19)

Used by build scripts and code generators on the build host. Their code is not in any shipped program.
autocfg 1.5.1, cc 1.6.0, cfg_aliases 0.2.2, cmake 0.1.58, cranelift-assembler-x64-meta 0.136.2, cranelift-codegen-meta 0.136.2, cranelift-isle 0.136.2*, cranelift-srcgen 0.136.2, dunce 1.0.5, find-msvc-tools 0.1.14, fs_extra 1.3.0, jobserver 0.1.35, pkg-config 0.3.34, rustc_version 0.4.1, rustversion 1.0.23*^, same-file 1.0.6, shlex 2.0.1, version_check 0.9.5, walkdir 2.5.0
### A4. In the lock file, never built (9)

Optional dependencies of features we do not switch on.
addr2line 0.26.1, cpp_demangle 0.5.1*, embedded-io 0.4.0, embedded-io 0.6.1, rustc-demangle 0.1.28, wasmparser 0.261.0, wasmtime-internal-fiber 49.0.2*, wasmtime-internal-jit-debug 49.0.2*, zlib-rs 0.6.8
