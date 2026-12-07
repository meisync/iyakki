# Slice 4 triage (87 rows) - read only, nothing run

Key: A one scenario proves the whole row; B one visible clause provable, rest stays unit/API (a split `a`/`b` sub-row is needed, or the scenario keeps a non-empty not-covered and cannot raise alone); C cannot be proved by a screen or a guest; D unclear for this harness.
Common route in QEMU (existing pattern, see F-SETUP-13/14, F-LAB-01, F-SHELL-62): `click-if-button Not now`, then either `key s` + `wait app=Settings` + `click-sidebar PAGE` + `wait app=Settings page="PAGE"`, or `skip-unless-button group NAME` / `click group NAME` / `click TILE`. Store is in group `Devices & System`, tile STORE, tab `Setup`, wait `text="This machine"` (F-SETUP-13). LAB/VOICE/LEARN/TALES/CALENDAR are in group `Ask & Create` (F-LAB-01; shell.rs:6434 lists CHAT RAG SKILLS CALENDAR TALES VOICE LAB LEARN as the home group).
No row of this slice is class A: every row either lists clauses a screen cannot show (model, camera, microphone, real update, k3s, sound heard, cloud) or has a split sub-row already.

| ROW | class | target | route to the screen | expectations (verified strings, file:line) | precondition | note |
|---|---|---|---|---|---|---|
| F-SDK-189 | B | qemu | already split: F-SDK-189a.scn (Settings, App events) | see F-SDK-189a.scn | scratch admin | original keeps Feature text; the raise goes to 189a, 189b unit only |
| F-SDK-189b | C | - | - | - | - | API part: twelve facet methods, NoAppEvents, fake with test clock; no screen shows them |
| F-SDK-191 | B | qemu | F-SDK-191a.scn exists (session-check app_events_late_after_away) | `(late)` marker in SAMPLE Heard log: crates/iyakki-app-sample/src/lib.rs:1294 (`note` adds " (late)") | SAMPLE app, link toggle via QEMU monitor | rest (EventRouter, EventActions, MemEvents rules) unit only |
| F-SDK-191b | C | - | - | - | - | API/semantics only |
| F-SDK-194 | B | qemu | `session-check: app_events_connectivity` (dist/qemu/session_checks_ui_defs.py:1147); SAMPLE Events pane | `Network: offline`, `Network: online`, `Power:`, `Session:`, `Last permission change:`, `Last setting changed:`, `Heard (newest last)` (crates/iyakki-app-sample/src/lib.rs:1327-1340) | SAMPLE with_events; QEMU monitor `set_link n0 off/on` | covers the pane clause (network/power/session lines, late marking). Shell adapters CoreEventsPort/CoreEventActions, recipe events_react.rs, app-check rules events-missed/events-late, guide, skill text: not covered (unit/py selftest). Needs a new scn file naming row F-SDK-194 with the check |
| F-SDK-212 | B | qemu | F-SDK-212a.scn exists (app_events_foreground) | Heard log "app lifecycle foreground/background" | SAMPLE | b part (announced once a frame, closing the window) unit only |
| F-SDK-212b | C | - | - | - | - | one-frame timing of a close; shell unit test only |
| F-SDK-213 | B | qemu | F-SDK-213a.scn exists (app_events_permissions) | `Last permission change:` lib.rs:1335 | needs cand4 image (session-check comment) | b: no-other-copy, merge, taken-away scope ends registrations: unit only |
| F-SDK-213b | C | - | - | - | - | API |
| F-SDK-214 | B | qemu | F-SDK-214a.scn exists | `Last permission change:` lib.rs:1335 | as 213a | rest (on_permissions, capabilities(), app-check rule) unit/py |
| F-SDK-214b | C | - | - | - | - | API |
| F-SDK-34 | C | - | - | - | - | partial 99: remaining items (dock.open, Access ABI 2, pinch, keyboard from wants_keyboard, pane manager) are not built; blocked on owner ABI decision. Nothing to prove yet |
| F-SDK-81 | C | - | - | - | - | core facet `Assistant` served in process only; `SocketCore` answers NoAssistant; API/fake with scripted model |
| F-SETUP-12 | B | qemu | Store, Setup, chip `Data` (as F-SETUP-14.scn), click card, then `Details` | card title `Graph database (for AI)` (crates/iyakki-shared/src/quickinstall.rs:319); popup rows `Licence` (store_setup_view.rs:532) with text starting `Neo4j Community Edition is GPL-3.0` (quickinstall.rs:426); `Same as typing` row `iyakki quick-install graph-db` (store_setup_view.rs:576, id quickinstall.rs:271) | nothing installed; k3s not needed to see the card | proves card, licence line, command only. Password Secret, 0600 file, namespace, manifest, pinned digest: unit/fakes. Card text must be found after scrolling (F-DRIVERS-53 style failure) |
| F-SETUP-15 | C | - | - | - | - | PVC guard on a real cluster (resize, immutable spec, StorageClass); QEMU `full` profile has k3s but a second Install on a real cluster is a soak, no visible clause |
| F-SETUP-16 | C | - | - | - | - | needs k3s + locked vault + hand-off giving up; "password waiting for your vault" shown only then; unit with fakes |
| F-SETUP-17 | B | qemu | Store, Setup; click the card by its hit label (title, comma, chip; store_setup_view.rs:106) of a card past index 32: `Video-site downloader (yt-dlp)` (Item::YtDlp index 37, quickinstall.rs:260,342) or `Full web engine for the browser (optional package)` (index 38) | popup shows `Close (Esc)` (store_setup_view.rs:505), `Licence` (:532) | none; | the named cards (Atheros, MediaTek, Hardware firmware) are hidden unless the machine reports missing firmware (store_setup.rs `base_shows` FwHardware/fw_def), so a clean guest cannot click them; the >32 index bug is proved with the always-shown cards. Row would need its Feature reworded to raise |
| F-SETUP-21 | C | - | - | - | - | assistant tool, hard ask card, plan_here on a device with firmware; chat/model path |
| F-SHELL-28 | B | qemu | Store, Setup, click card `Elasticsearch`, then `Details` | `Installer steps` (store_setup_view.rs:575), `Licence` (:532, Elasticsearch text quickinstall.rs:427), `Same as typing` (:576); group titles `Cluster`, `Runtimes`, `Voice`, `Local models` (quickinstall.rs:148-153) | nothing installed | order text format `1. k3s -> 2. Elasticsearch` not verified (qi::order_text), use regex `Installer steps`. Detached jobs, install itself, licence gate: fakes/unit |
| F-SHELL-40 | C | - | - | - | - | needs a panic in an app; no panic-injection hook exists (grep found none); crash card text crashcard.rs:36 only reachable after a real panic |
| F-SHELL-43 | B | qemu | Store, Installed section, key `i` (store.rs:1095) opens form `Install from a file`; `text /nonexistent-iyakki-path`; then `click Browse` | form title `Install from a file`; field `File path`; button hit label `Browse` (crates/iyakki-uikit/src/widgets.rs:402-411, text `Browse…`); chip `does not exist` (iyakki-uikit/src/filepicker.rs:258); picker buttons `Up`, `Home`, `New folder`, `Drives` (filepicker.rs:890) | guest admin; Esc afterwards | one form of ~20 proves Browse + chip + modal only; the other forms, drop, sort, extension filter, `your account may not use it`: unit. Key name for Ctrl+O not checked |
| F-SHELL-47 | C | - | - | - | - | pointer sprites/hotspots on a real framebuffer; QEMU screenshots do not carry a reliable cursor; fakes only so far |
| F-SHELL-49 | C | - | - | - | - | Scan QR needs a camera and a phone screen (clip_scan.rs:213 popup is reached only through the clipboard history with a camera); no QR source in a guest |
| F-SHELL-51 | C | - | - | - | - | painting cost / partial present; performance on a real screen, no clause a text screen shows |
| F-SKIN-07 | B | qemu | F-SKIN-07a.scn exists (Display page themes) | see F-SKIN-07a.scn | - | 144-case matrix unit only |
| F-SKIN-07b | C | - | - | - | - | API/matrix part, unit tests |
| F-SND-10 | B | qemu | F-SND-10a.scn exists: Settings, Sound | `Mix sounds` | - | 10a already written and (per AUTOTEST.md) run once |
| F-SND-10b | C | - | - | - | - | audiosink routing, status line of the mixer, selector rule: unit |
| F-SND-16 | C | - | - | - | - | dialog needs the full web engine playing audio and a second stream owner; reconnect after Stop it unseen even on the Mac |
| F-SND-17 | C | - | - | - | - | radio vs browser page playing; needs the real engine |
| F-SND-19 | C | - | - | - | - | Microphone section appears only with a capture device; QEMU guest has none (AUTOTEST.md batch F: F-SND-19 dropped); `Test microphone` needs a real input |
| F-STUDY-01 | C | - | - | - | - | plans are created by chat tool/model; LEARN page text `No study plans yet. Ask the assistant in the chat` (crates/iyakki-tile-learn/src/draw.rs:55) only shows the page exists, not the date maths. Unit only |
| F-STUDY-03 | C | - | - | - | - | chat tools with approval; a model must call them |
| F-STUDY-05 | C | - | - | - | - | lesson streams from a model; none in guest |
| F-STUDY-06 | C | - | - | - | - | lesson page needs a lesson (model); TTS read aloud |
| F-TALES-02 | C | - | - | - | - | reading aloud: sound heard, speech engine; (sound verbs only judge energy, not words) |
| F-TALES-09 | C | - | - | - | - | needs a real browser with speechSynthesis; headless Chrome ignored test, not the harness |
| F-TALES-18 | C | - | - | - | - | picture model output and files; decode safety; fakes |
| F-TALES-19 | C | - | - | - | - | word highlight while a speaker reads; needs sound and story |
| F-TALES-20 | C | - | - | - | - | picture model; asks per chapter |
| F-TALES-21 | C | - | - | - | - | timing (1 ms/16 ms frames) measured by benchmark |
| F-TCFG-09 | C | - | - | - | - | tenant config enforcement (egress, git remotes, providers); needs tenant data dir and a model; unit with fakes |
| F-TOK-01 | C | - | - | - | - | per-request token log and chat footer need a real model run |
| F-TOK-02 | C | - | - | - | - | routed tool list sizes: unit budget test; footer needs a model |
| F-TOK-04 | C | - | - | - | - | ignored live harness against a model server |
| F-UPD-10 | C | - | - | - | - | grouped inbox notice needs a source that has updates; no `net` fake profile exists (AUTOTEST.md gaps) |
| F-UPD-18 | C | - | - | - | - | applying kernel/boot/base on a real boot partition with rollback; fakes only; needs real hardware/disk |
| F-UPD-22 | C | - | - | - | - | boot-only component update vs root image pointer; Mac mini case; needs an update pack on a real boot volume |
| F-UPD-23 | C | - | - | - | - | record after restart across a real boot update; needs real boot partition |
| F-UPD-24 | C | - | - | - | - | `Last system component install` line appears only after an install (Settings, System update); no install can be run in a scratch guest |
| F-VAULT-05 | C | - | - | - | - | chat rules, vault_request tool, input guard: model needed |
| F-VAULT-07 | B | qemu | `key s`, Browser page (as F-VAULT-08.scn), `scroll down` | section `What is kept of protected browser data` (crates/iyakki-apps/src/apps/settings_browserchoices.rs:47); row `Write back: every 10 minutes while it changes` plus note `(acts once Protect browser data is on)` (:53, :49); button `Change (Z)` (:56); after key `Z` toast `Write back every 30 minutes.` (:79, STEPS 0,5,10,30,60 at :14) | default checkpoint is 10 (note in FEATURES.md; verify before writing) | the checkpoint itself (profile sealed every N minutes only if changed) is unit; the existing session check browser_data_protection (session_checks_ui_defs.py:1301) shows protection works in the guest, a long soak could add a real seal but needs a running browser |
| F-VAULT-10 | C | - | - | - | - | reader browser's data file moved into the sealed profile; needs a running reader browser and sealed state |
| F-VOICE-21 | C | - | - | - | - | lit word vs heard audio; simulation only, needs sound and TALES |
| F-VOICE-25 | B | qemu | `key s`, sidebar `Voice` (settings.rs:342); admin | row `Dictation ends on a pause` value `on - after 1.5 s of quiet following your speech (u switches off, U changes the length)` (settings_voice.rs:526; defaults auto_stop true, pause_ms 1500, iyakki-voice-model/src/voice.rs:221); `key U` toast `A pause of 2.0 s ends a dictation.` (:306, cycle 1,1.5,2,3); `key u` toast `Dictation now ends only when you stop it.` (:85); `key K` toast `Keep listening is on: after each pause the text is written and it listens again until Stop.` (:90) | scratch admin account; em dash in the page text, use regex for it | the pause detector, noise learning, listening again: unit with simulated levels; needs a mic. Row stays B |
| F-VOICE-26 | B | qemu | Settings, `Voice`, `key W` | row `Correct my wording` value `off - dictated text is exactly what was heard (W switches on)` (settings_voice.rs:527); after W toast `Correct my wording is on: dictated text is tidied by the chat assistant before it lands in the box.` (:97) | `dict_fix_set` may refuse without a configured model: verify before writing; admin | tidying itself, guards, consent, Show original/Undo: model + unit |
| F-VOICE-27 | C | - | - | - | - | assistant tools dictation_wording_status/set, text_tidy: chat/model |
| F-VOICE-28 | C | - | - | - | - | push to talk loop, barge-in, spoken answers: microphone and model; wake phrase experimental |
| F-VOICE-29 | B | qemu | group `Ask & Create`, tile `VOICE`, tab `DICTATE` (voice_ui.rs:77) | pane header `Assistant` (voice_assist.rs:348, assistant_open default true) or opener `Assistant ▸` (:334); chips `Fix grammar`, `Shorter`, `Longer`, `Formal`, `Friendly`, `Bullets`, `Summarise`, `Translate` (voice_assist.rs:36); buttons `Apply`, `Discard`, `Undo` (:419) | window >= 700 px wide so the pane sits beside the text (voice_ui.rs:243); no model needed to see chips | proposal with marked words, selection-only revise, 20-step undo, `text_revise` tool: scripted model/unit. Chip click needs a model |
| F-VOICE-30 | C | - | - | - | - | background correction with a model and a recorder |
| F-VOICE-32 | C | - | - | - | - | empty STT results five in a row; recorder + STT |
| F-VOICE-33 | C | - | - | - | - | in-house wake phrase CNN; trained on synthetic data; experimental |
| F-VOICE-36 | C | - | - | - | - | echo canceller on recordings; needs real room acoustics |
| F-VOICE-37 | C | - | - | - | - | spoken result of finished work through the waker; needs assistant, mic, pending ledger |
| F-VOICE-39 | C | - | - | - | - | glyph shows only while the real microphone is open or muted; guest has no capture device |
| F-VOICE-40 | C | - | - | - | - | `(spoken)` mark on a turn spoken to the assistant; needs a spoken turn |
| F-VPN-02 | B | qemu | `expect-sh` on the guest: write a small .ovpn with printf into /tmp, run `iyakki vpn inspect FILE` (crates/iyakki-core/src/main.rs:319, iyakki-vpn/src/inspect.rs:562-589); exit 0 accepted / 1 refused | output lines `IYAKKI VPN profile check` (inspect.rs:470), `1. Kind: OpenVPN profile (.ovpn)` (:466,472), `Needs a user name and password: YES` (:479 for a bare auth-user-pass), verdict words `ACCEPTED`/`REFUSED` (:46-48), `Inline blocks (counted, never printed):` (:497) | none; `real` hw path cannot use expect-sh, QEMU can; the same parser as the import (`ovpn::parse("check")`) | covers allow-list, refusals, inline secret blocks counted, auth-user-pass. `assemble` putting secrets back and the route/DNS option checks are not visible in `inspect`: unit. Output uses `->` or `-` spacing: use regexes |
| F-VPN-06 | C | - | - | - | - | catalogue entry of the OpenVPN download: stops with a reason because no address is set; row still lists work to do (download, spawn, pushed options) |
| F-VPN-09 | C | - | - | - | - | DNS-driven routing with NAT redirect, tunnel up/down; needs a real tunnel |
| F-VPN-12 | B | qemu | F-VPN-12a.scn exists: Settings, VPN | `VPN` | admin only | rest of the page (import, guard chips, delete after asking, detail panel never shows a key) unit |
| F-VPN-12b | C | - | - | - | - | API and rule part |
| F-WEB-15 | B | qemu | F-WEB-15a.scn exists: Settings, Remote access | `Use this desktop from a browser`, button `Serve this desktop to browsers` (skip-unless-button) | admin | switching it on, fingerprint check, port change, audit `settings.web_access`: unit |
| F-WEB-15b | C | - | - | - | - | API and rule part |
| F-WEB-53 | D | browser | Tiles page of the web service, tile `chat` (tiles.rs:211 area) | Send button drawn at crates/iyakki-tile-chat/src/lib.rs:494 | needs a new suite part in dist/browsertest | tile is drawn on a canvas by WASM: its text is not in the DOM, so an `expect-text` style check does not exist; `suite:` scenarios can only name an existing run_pages.py part (tilesuite compares canvas pixels with goldens). Unclear what a scenario may assert |
| F-WEB-56 | D | browser | Tiles page, tile `Settings (overview)` (crates/iyakki-agent/src/webservice/tiles.rs:211) | list entry title `Settings (overview)`; tile draws `Overview` (iyakki-tile-settings/src/lib.rs:186) | new suite part | same canvas limit as F-WEB-53; a scenario could assert the tile is listed and opens, not what the canvas shows |
| F-WEB-59 | C | - | - | - | - | assistant suggestion diff needs a run with a model (service domain `assist`); fakes only |
| F-WEBDEV-01 | C | - | - | - | - | real browser clipboard (ClipboardItem, permission prompts, gestures); the harness has no paste |
| F-WEBDEV-06 | C | - | - | - | - | cloud mode with the page's sound/camera on; no real browser media |
| F-WEBDEV-07 | C | - | - | - | - | session sound to a browser with jitter buffer; heard in a browser; latency unmeasured |
| F-WEBDEV-08 | C | - | - | - | - | VOICE/CAMERA via browser mic/camera: a click and a real device |
| F-WEBDEV-09 | C | - | - | - | - | red sign while a browser device is live: needs live media |
| F-WEBDEV-10 | C | - | - | - | - | media policy rules (iyakki-sec): API logic, unit only; no setting to flip on a screen |
| F-WEBDEV-11 | C | - | - | - | - | where session sound plays (browser vs machine): needs sound in a browser and a card |
| F-WEBDEV-12 | C | - | - | - | - | camera tile in a browser session, real camera and page errors |
| F-WEBSVC-07 | C | - | - | - | - | HTTP routes of the cloud profile; `expect-http` is skipped on QEMU (AUTOTEST.md runner gaps: no forwarded web port) and flows ran on a fake engine |
| F-WEBSVC-08 | C | - | - | - | - | write needs a second approver (another sign-in); API client, no screen |
| F-WEBSVC-13 | C | - | - | - | - | `/metrics` with a scope: named runner gap (expect-http skipped on QEMU); needs a paired computer holding `api:metrics` |

## Summary

Counts by class (87 rows): A 0, B 19, C 66, D 2, not done 0.
- B (19): F-SDK-189, F-SDK-191, F-SDK-194, F-SDK-212, F-SDK-213, F-SDK-214, F-SETUP-12, F-SETUP-17, F-SHELL-28, F-SHELL-43, F-SKIN-07, F-SND-10, F-VAULT-07, F-VOICE-25, F-VOICE-26, F-VOICE-29, F-VPN-02, F-VPN-12, F-WEB-15.
- D (2): F-WEB-53, F-WEB-56.

Of the 19 B rows, 9 already have a visible-clause scenario (the 10a/12a/15a/07a/189a/191a/212a/213a/214a sub-rows); new scenarios still to write: F-SDK-194, F-SETUP-12, F-SETUP-17, F-SHELL-28, F-SHELL-43, F-VAULT-07, F-VOICE-25, F-VOICE-26, F-VOICE-29, F-VPN-02. None of these can raise its original row on its own (each leaves API clauses): they need the `a`/`b` split first. Every `b` sub-row in the slice is C by nature.
Unverified items to check before writing a scenario: the key name for Ctrl+O, exact `order_text` arrow of Installer steps, whether the Setup card is visible without scrolling, whether `W` is refused without a model, the F-VAULT-07 default interval.
