# Store the version of every layer (plan, 2026-12-01)

Owner, 2026-12-01: "Better to store the version of layers." Cause: KI-3917. A core built with the `device` profile from today's tree was hot-pushed over an image built from another tree; the
device accepted it (the delta matched the file), and the Lenovo then stuck at sign-in. Nothing recorded which tree, profile or contract each layer came from, so nothing could say "these
two do not belong together". `LAYERED-ROOT-DESIGN.md` already gives each layer `provides` and `requires` interface numbers and refuses a layer SET that does not fit, but only at image
update; a hot patch (`push-apps`) skips it, and the device does not keep or show the versions.

## 1. The record (one per layer, kept on the device)

`/etc/iyakki/layers.json`, written by the image build and **rewritten by every patch that replaces a layer's files**; plain JSON, signed with the image's manifest:

| Field | Meaning |
|---|---|
| `layer` | base, core, ui, apps (the names of `layers.txt`) |
| `version` | the product version (0.1.0-alpha.12) |
| `commit` | the source commit the layer was built from (short and full) and whether the tree was clean |
| `profile` | the cargo profile and the target (`release`, `device`, `x86_64-unknown-linux-musl`): a `device` layer over a `release` one is **named** |
| `built` | build time and the host name class (the build machine, not a person's name) |
| `sha256` | of the layer's files (the manifest hash) |
| `provides` / `requires` | interface numbers, as in `layers.txt` (core contract, client protocol, UI SDK version, tile ABI) |
| `by` | image, patch (who pushed it: a developer computer's name, never an address) |
| `previous` | the record this one replaced (version, commit, sha256), so a rollback knows where to go |

## 2. What uses it

1. **`iyakki dev info --layers`** and the Settings page of the device list every layer with its version, commit, profile and age, and flag a **mismatch** in words ("core is built from
   a different tree and profile than ui and base").
2. **The patch check.** `push-apps` and `patch apply` carry the new layer's record and the record they were built against. The device **refuses** when the base record is not the one on the
   device (not only the file hash), when a `requires` is not met by the other installed layers, or says **"different profile or tree: this may not boot; push anyway?"** (a
   developer computer with the shell scope can say yes; the answer is audited). A refusal names the field that differs.
3. **A truthful patch list.** `dev patch list` shows `applied`, `pending (next start)` or `not applied: why`, and the record each patch produced; a patch that a restart did not apply is
   said to be lost, not left reading "next start" (KI-3917).
4. **A rollback by version.** "Go back to core 0.1.0-alpha.12 @ commit c718cab" restores the `previous` record; the watchdog's automatic rollback (20 s) names the version it went back to.
5. **A history.** Every layer change is an event (who, when, from version to version, image or patch, why a check was overridden): the same event model as the feature ledger
   (FEATURE-LEDGER-PLAN.md), shown in the IDE on the machine's page and by `dev info --layers --history`.
6. **The gate and the store.** The gate image carries the records; the component store (COMPONENT-UPDATES-PLAN.md) publishes them in its signed manifest, so an update can be refused before download when a layer does not fit.

## 3. Slices (test first; each its own row)

1. **F-UPD-32 the record**: the build writes it, the device reads and shows it (`dev info --layers`), a parser and a writer with golden files, unknown fields kept.
2. **F-UPD-33 the patch check**: base record and `requires` checked by the device before anything is written; profile or tree mismatch asks; refusals in words; the record rewritten on apply.
3. **F-UPD-34 truthful patch state and rollback by version**.
4. **F-UPD-35 the history** as events, shown in the IDE and by the client.
5. **F-UPD-36 the store and the gate**: records in the signed manifest and in the gate image; an update refused before download when a layer does not fit.

Rows are `planned` until built; Test only for what ran (a real device or a QEMU guest for the patch check).
