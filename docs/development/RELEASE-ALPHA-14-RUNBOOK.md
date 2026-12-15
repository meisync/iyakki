# Release alpha.14 runbook (GitHub pre-release with downloadable images)

Owner decision 2026-12-03: one x86_64 lean image, one Raspberry Pi 5 image, one KV260 image, each with the writer `iyakki-usbwrite` (F-SDK-9935) and `install.sh`. **Nothing is published until the owner says go.** The staging tool only creates a DRAFT pre-release and has no way to publish. Tools: `dist/release/stage-release.sh`, `verify-release.sh`, `install.sh` (row F-SDK-9937).

## Order of steps

| # | Step | Who | Check (tick) |
|---|---|---|---|
| 1 | Gate green on the alpha.14 line (`make release green`, one run, no other build on the AMD host meanwhile) | lead | [ ] gate PASS, run id noted |
| 2 | Build the three images: x86_64 lean (`iyakki-VERSION-x86_64-lean.img.zst`), Pi 5 (`dist/rpi/make-pi-image.sh`, then `zstd`), KV260 (`dist/kv260/repack-kv260-image.sh`, then `zstd`). Signed builds need the Secure Boot key in the environment | lead | [ ] three files, non-empty, names exact |
| 3 | Boot-test EACH image in QEMU (x86_64 only; Pi 5 and KV260 cannot run in QEMU as the boards do) | lead | [ ] x86_64 boots to sign-in; [ ] Pi 5 and KV260 files pass their own image checks |
| 4 | Boot-test on real hardware: x86_64 stick on at least one Mac mini and one PC; Pi 5 card on the board; KV260 card on the board | owner (lead helps) | [ ] x86_64 [ ] Pi 5 [ ] KV260; write what ran into a `tested.md` (used by `--tested-file`) |
| 5 | Collect legal-info (`dist/buildroot/legal-collect.sh` flow, one archive, or one per image) and run the licence gate on the three images | lead | [ ] `iyakki-VERSION-legal-info.tar.zst` present; gate green |
| 5b | Security check (standing step, owner 2026-12-09): `cargo deny check advisories` on both lock files runs in the gate (`alpha-check.sh`, row "cargo deny advisories"); every advisory still reported needs a dated line in `dist/release/advisory-ignores.txt` (renew or fix any older than 30 days); `stage-release.sh` puts the "## Security check" section (`dist/release/security-notes.sh`: date, advisory database commit, counts, crates updated since the last release tag, remaining ignores with reasons) into the draft notes. Update outside crates first (`cargo update -p NAME --precise VER`, then the tests of their dependents) | lead | [ ] gate row PASS; [ ] ignore list reviewed; [ ] notes section read |
| 6 | Build `iyakki-usbwrite` static (musl, x86_64) on a build host, not on the AMD host during a gate | lead | [ ] `file` says static; `iyakki-usbwrite list` runs |
| 7 | Dry run: `IYAKKI_RELEASE_KEY=<key path> sh dist/release/stage-release.sh --tag v0.1.0-alpha.14 --images DIR --usbwrite BIN --install dist/release/install.sh --out STAGE --tested-file tested.md --dry-run` | lead | [ ] plan names every file; no gh call |
| 8 | Stage the draft (same command without `--dry-run`, add `--repo OWNER/REPO`). The key path comes from `IYAKKI_RELEASE_KEY`; the key lives outside the repository, mode 600 | lead (key holder runs it) | [ ] it says "draft pre-release ... created" |
| 9 | Verify the staged folder: `sh dist/release/verify-release.sh --pubkey legal/downloads-manifest.pub STAGE` | lead | [ ] "verified" |
| 10 | Read the draft on GitHub: title, notes, every asset present and the right size, "Pre-release" ticked, "Draft" still on | owner | [ ] notes read to the end; [ ] the not-tested statements are true |
| 11 | Download the assets from the draft into an empty folder on another computer; run `verify-release.sh`; run `sh install.sh x86_64 0.1.0-alpha.14` against a spare stick | owner | [ ] sums, signature, writer ask the disk name twice |
| 12 | The owner says go. The owner publishes the draft on GitHub (the button), nobody else, no script | owner | [ ] published; [ ] tag points at the tested commit |

## Not done as of 2026-12-03 (do not claim otherwise)

* No image of this line has been built or booted for the release; the staging tool was tested with fakes only (fake `gh`, a made-up key, tiny files). Nothing has ever been uploaded.
* Raspberry Pi 5 and KV260 boards: only first runs from 2026-11-24 exist (see docs/TESTED-HARDWARE.md); no run of the alpha.14 images.
* Writers for macOS and Windows do not exist (the notes say so).
* **Open question: where the public verification key is published.** The key is the downloads-manifest key (`legal/downloads-manifest.pub` in the source). `install.sh` and `verify-release.sh` only use a key file the person gives them (`IYAKKI_PUBKEY`, `--pubkey`, or `./iyakki-release.pub`); without one they say the signature was NOT checked. The owner must choose a place that is not the same download.
* **Open question: the release address.** `install.sh` has a placeholder base (`IYAKKI_RELEASE_BASE`, default `https://github.com/meisync/iyakki/releases/download`); confirm the repository before step 8.
* `iyakki-usbwrite` real USB write is still Manual needed (docs/development/USB-LEAN-WRITER.md); Secure Boot enrolment from a public release was never walked through by a newcomer.

## If something goes wrong

The tool stops (and uploads nothing more) if `gh` does not report the release as a draft. Delete a bad draft by hand on GitHub and stage again with a new or the same tag. Never publish to fix a typo.
