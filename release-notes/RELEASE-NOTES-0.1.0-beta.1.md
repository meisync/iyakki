# IYAKKI 0.1.0-beta.1: release notes

*An OS for agents.* The release after [alpha.16](RELEASE-NOTES-0.1.0-alpha.16.md), cut on 2026-12-15. It is written for students, researchers, hobbyists and small companies who want
to try IYAKKI on a spare computer or a spare stick. It is a development and test image. A beta here means we stopped adding big features and are fixing bugs; it does NOT mean
ready for your data, and it promises nothing about stability, data formats or upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)).
Do not put data on it that you cannot lose, and do not put the machine on the open internet. The installer erases the whole drive you choose.

**Gate status, stated plainly:** there is no single green run on the final tree. The full gate of 2026-12-15 (started 06:04 on commit 0b795b8ee) ended with core 445 of 445 and apps 269 of 269 test programs green and the slow bucket 134 of 134 ok. Its verdict is FAIL for one bookkeeping reason only: twelve lane branches had no line in the branch tracker. That was fixed in docs-only commits (the tracker lines, three golden files, one ignore line and the desktop window's lock file) and no source code changed after it. Three tests failed in parallel and passed alone, and count as flakes: the story silence test, the work hub inbox credential test and an IDE tasks test; the cause of the first two is found on a branch and not yet in this tree. A fourth test, the corehandle live-apps test, failed in two earlier gate runs and passed in this one; its cause is also found on a branch and not merged. The release image (no vendor firmware) was built, signed, booted in QEMU and its content scan passed in a separate run of the image stage on the same code; the licence check of the sources passed.

**Device checks:** on 2026-12-14 and 2026-12-15 an image of this line ran on a Lenovo, an HP Pavilion 16, a Mac mini 2018 and a Mac mini 2014 (about 17 hours up), and a new image booted on an AMD KV260 and a Raspberry Pi 5 from a card and was driven by hand. A MacBook Pro 14,1 ran an older image of 2026-12-11. The release image built for this tag was booted in QEMU only, not on hardware. Hardware has been seen only on the machines and builds listed there; anything else is untried.

## How to read the numbers

FEATURES.md counts every feature row. We publish the numbers both ways (D-BETA-BAR-1210, `python3 dist/features/progress-stats.py`, run 2026-12-15 on the commit before the notes were filled):

| | rows | Impl | Test |
|---|---|---|---|
| Counted rows (about 153 parked rows left out) | 3068 | 99.6% | 65.9% |
| All rows, parked ones included (`PARKED=0`) | 3221 | 94.9% | 62.8% |

Please read the first line with care. Impl 100% on counted rows rests largely on splits and parking: a row whose built part was finished and whose unbuilt part was moved
to a new parked row now counts as 100. Four lanes moved 102 rows to Impl 100 in the last days. By their own merge notes, at least 30 of those were split into parked rows, about 14 only wait for a real run, and
new code was written for a minority (one lane counts 6 of 32 rows with code); the rest were re-scoped to existing rows or re-rated. So "Impl 100" does not mean every planned feature exists. The 94.9% line is the closer picture. "Test" is the share of tested behaviour, and most of it
is fakes, scripted channels and loopback runs, not real machines. Parked rows keep status planned (never deprecated) and a note saying why.

## What is in it

* **Approval cards answered only at the screen (R-2).** The assistant's "Allow once" card, the Agents-pane card and the WASM tile card take ALLOW only from a press at the
  screen itself, or from the signed-in person's own web session. Deny and Pause work from anywhere. `dev input`, `dev click`, a resume-ticket session and a fleet
  master's screen input are refused. One exception: the **Trusted dev computer** switch, off by default, turned on by the person at the screen, shown as a badge and audited,
  lets a paired computer answer cards on a test machine (D-BETA-R2). It is for test machines; leave it off elsewhere (F-DEVMODE-33).
* **Security fixes from the review of 2026-12-10:** R-1 (a fleet shell line card now shows the line itself), R-3 (archive unpack no longer follows a chain of links out of
  its folder), R-4 (the review card shows the master's own list of changed files and the bundle hash, not the worker's claim), R-5 (external coding agents are refused
  in background runs), R-6 (a provider key goes over plain http only to this computer), R-8 (the object store's local-network check parses the address), R-9 (`git_fetch` takes
  only a known remote or a workspace folder) and R-13 (fleet logs read only their own fleet's folder; kept bases capped at 2 GiB).
* **Fixes found by the test lanes:** secrets are redacted longest first, stored kubeconfig escapes and explicit keys are refused, backup credential lines with line breaks are
  refused, and the credential guard now removes flag, header, query and basic-auth secret forms. Vault and Git keys Delete need a chosen row (KI-4038, KI-4000).
* **Background runs that wait or are blocked** (F-IDE-163/164), **fleet member names and roles** (F-FLEET-58..65) and **workspace clones with chat tools** (F-GIT-22..24).
  Fleet is experimental.
* **Tests.** About 35 rows rose to Test 70 on real loopback, file, socket and TLS runs on a Mac, a Linux pod and the Lenovo. Fakes-only rows stay at 50 at most.
* **Out of scope for this beta:** Raspberry Pi 5 and KV260 images. 27 known-issue entries are marked so; no ARM image is attached.

## Known problems worth knowing (not fixed)

KNOWN-ISSUES.md on the base commit shows **BUG 149, UNPROVEN 314, LIMIT 226** (689 open entries). BUG is a real defect, UNPROVEN means written and tested with fakes but never tried on
the real machine, LIMIT is an intended limit. [Recount: KNOWN-ISSUES counts to be re-run on the release commit.] The top of the list, in plain words, is in
[docs/development/BETA-KNOWN-ISSUES-SUMMARY.md](../docs/development/BETA-KNOWN-ISSUES-SUMMARY.md). The ones most likely to matter:

* **The developer namespace's network policy is not enforced (KI-7200, related KI-6470).** On the Lenovo the `dev-default-deny` policy exists but a test pod could still reach the
  home network, the router and another computer's k3s. If you use the developer namespace (k3s jobs), treat pods there as able to reach your local network.
* **The installer erases the drive you choose** and the data volume is not encrypted (KI-001).
* **Firewall, Outgoing: Delete removes a rule with no question** (KI-3999). **Do not install the NVIDIA CUDA driver** in the beta (KI-6471, KI-6473, KI-1051): it reset one
  Lenovo and left a half install. A command that waits for an answer in the AI IDE terminal can freeze the screen (KI-3913).
* **Sleep on Apple T2 MacBooks** wakes badly (KI-073); the USB-C touch monitor on the Mac mini can act as a mouse after a cold boot (KI-077).
* **No real two-computer fleet run has been done.** Fleet, and everything that depends on it (workspace clones across members, fleet roles), is tested with fakes and scripted channels.
* **Bluetooth phone features, the GitHub update path and the macOS window** have not been used on real hardware or a real release.

## Security items that are disclosed, not fixed

* **H1 account binding is deferred to beta.2** (D-H1-BETA2): the first attempt locked people out of the sign-in screen on a Pi 5. Until it lands, the UI program is trusted
  to state a person's press and to ask for its own approval ticket (R-15). This is held back today only because the UI socket admits just root and its owner.
* **Open review items:** R-7 (`file:` and `env:` key references read anything the core can read), R-10 (the FTPS data connection is tied to the control connection by address
  only), R-11 (a stranger on the LAN can trip a folder share and lock the owner's FTPS logins), R-12 and KI-6520 (one press ticket for the router and fleet tools),
  R-16 (a password web session counts as the screen), KI-6521 (a check-then-write window in `resolve_in`), KI-6522 (a provider with a key on a LAN name needs https), KI-6523.
* **S-4:** the firewall's remote-desktop preset opens port 8443 to local networks by default (KI-3987). **S-9:** the UI program runs as root (KI-3988).
* **KI-7500 and KI-7501:** the signed-in web session can allow a card as the person at the keyboard can; and the phone card, the camera card and the app-files card are not
  gated yet, so a press from a non-screen route can still allow them.
* **Not checked by anyone:** the review of 2026-12-10 was done by reading code. Nothing was run on a device for it, and a number of areas (listed in the review) were only
  grepped or not read. Nothing here is a claim that the system is secure.

## Security check

* Date: 2026-12-15. Tool: `cargo deny check advisories` on both lock files (`Cargo.lock`, `crates/iyakki-gui/Cargo.lock`); advisory database commit: 08315c0 2026-12-15.
* workspace: 3 advisory id(s) reported, 0 yanked crate(s).
* crates/iyakki-gui: 11 advisory id(s) reported, 0 yanked crate(s).
* Not in the ignore list: 0. Every remaining advisory below is listed with its reason and the owner decision it waits for.

### Crates updated since v0.1.0-alpha.16

* untrusted 0.9.0 -> 0.7.1, 0.9.0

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

## What was not verified

No gate, image, QEMU boot or device result is claimed in this draft. Counts above are from the base commit 52d64601a and will move on the release commit.
