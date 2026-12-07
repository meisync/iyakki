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

## 4. What is built (2026-12-05, lane layer-versions)

* **Record in force.** `patch::effective_layers` = the image's `/etc/iyakki/layers.json` with, over it, the `layer-record.json` of every active patch that carries one (highest priority last). The image file is never edited: the record lives with its patch, so removing a patch, a rollback and a restart all give the same answer from the same files. `layer-record.json` has `via` (the patch id) and `previous` (the record it replaced; a push that replaces an earlier push of the same layer points at the record under both, not at the push it drops).
* **Patch check (F-UPD-33).** `Manifest.layer` (a `PatchClaim`: the new record, the record it was built against, an override reason) is checked in `plan`, again in `apply` and in the live `push`, before a byte is written (`iyakki-shared::layerpatch`). A base that differs (version, commit or sha256, each named) or a `requires` nobody meets is refused. A different profile or tree is a question; only a computer with the shell scope and its approval can answer it (`override_reason`); the answer, the questions and the reason go to the history. A claim built against the image is accepted over an earlier patch of the same layer (the dev loop pushes again and again). A patch with no claim is applied as before.
* **Truthful list and rollback (F-UPD-34).** Each patch state remembers the start it was stored in (`stored_boot`). `dev patch list` gives `state`: `applied`, `pending (next start)` or `not applied` with `why`; a stored patch that a later start did not mount is `lost` (once in the history). `POST /v1/dev/patch/rollback` and `rollback_layer` go back to the record named in `previous`, only when version and commit match what the record says; the 20 s watchdog (`live::discard`) writes a `rolled-back` event by `watchdog` that names the version it went back to; `GET /v1/dev/patch/live/status` carries it as `last_rollback`.
* **History (F-UPD-35).** `iyakki/layer-history.jsonl`, the feature ledger's model (`iyakki-shared::layerhistory`): header line, unknown kinds and fields kept, a torn last line skipped and cut, a newer major version refused in words. Written by apply, remove, rollback, the watchdog, a lost patch, and by a good start that sees a new image (`observe_image`). Read by `GET /v1/dev/patch/layers`, `dev info --layers --history`, `dev patch layers` and the chat tool `layer_versions`. NOT yet drawn on a page of the AI IDE or Settings.
* **Store and gate (F-UPD-36).** The store's signed `components.json` carries `layers` (the records of the release; `store component publish --layers LAYERS.JSON`); a publish whose records do not fit each other is refused; the device's component plan (`components::plan`) puts them over its own records and blocks the part that would break a `requires`, before any download. NOT yet done: the image build writing `etc/iyakki/layers.json` into the gate image (`dist/buildroot/lean-image.sh` still has to call `layer-record.py`), and the nightly publish passing `--layers`.
