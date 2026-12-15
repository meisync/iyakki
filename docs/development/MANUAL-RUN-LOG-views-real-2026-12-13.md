# Manual real-run log, lane views-real, 2026-12-13

Pattern of MANUAL-RUN-LOG-sample-real-2026-12-13.md. Machines: Lenovo Legion Pro 5 `lenovo-105` (192.168.68.105, 2560x1600) and Mac mini 2018 `macmini-disk` (192.168.68.102, 3840x2160), both with UI program 71331d025486 (`dev ps`). Dev client `target/debug/iyakki dev --device NAME`; `state` read before input. Widget test bench setting was OFF (left OFF). Nothing was built for the runs. The AMD PC was not used; only the two feature checks ran on a Mac (below).

Screens (outside the repository): `~/iyakki-work/views-real-run/` (lenovo-v-*.png). Mac mini 4K screenshots timed out ("the display may be busy") on three tries in this pass; `dev state` text is the evidence there.

| Id | Row | Machine | Steps | What was seen | Not covered |
|---|---|---|---|---|---|
| vr-1 | F-SDK-160, 163 Cameras Deny | Lenovo | SAMPLE > Cameras, `click "Deny"`, `dev shell --system` look for open video0, `click "Back to the list"`, `click "Show 1 camera"` | Card with five answers; Deny: "Not shown / You said no.", no process held /dev/video0; the list kept the camera ticked with "(Connecting)" (odd word, left as seen); Show again asked the card again. `lenovo-v-cam-deny.png` | |
| vr-2 | F-SDK-160 Allow just this once | Lenovo | same, `click "Allow just this once"`, two screenshots, `click "Close"`, `click "Show 1 camera"`, Deny | Live sign and a real room picture, the two screenshots differ; after Close the card was asked again. `lenovo-v-cam-once1.png`, `-once2.png` | grid, PTZ, zones, REC, Always allow |
| vr-3 | F-SDK-100, 101, 9965 Files | Lenovo, Mac mini 2018 | SAMPLE > Files (shows "Its own folder", Allow my Documents button); New folder, `input text zz-views-real`, Enter; card; Allow; Rename (field prefilled, so the new name was appended); Allow; Delete; Deny (kept); Delete; Allow | Every change asked first ("sample wants to make the folder ...", "rename", "delete ... from its own folder"); Deny kept it; Allow made, renamed and removed it; nothing left in the home. `lenovo-v-files-card.png`. On the Mac mini the same, but with an empty rename field, Enter asked to rename `audio` to `audio` and Delete (no row chosen) asked to delete `audio`; I pressed Allow and the default `audio` folder of SAMPLE's own folder was removed; I made it again with New folder `audio` (same state as before). KI-9983. | Allow my Documents card |
| vr-4 | F-SDK-104, 105 Edit | Lenovo, Mac mini 2018 | SAMPLE > Edit, click `line 2`, End, `input text " ZZEDIT"`, Undo, Redo, Save, Notes; then undo by BackSpace x7, Save | Typed text appeared, Undo removed it, Redo put it back, Save turned the line into the note "Resize the window ZZEDIT" in Notes; restored to "Resize the window" on both. `lenovo-v-edit-typed.png` | assistant proposal review, find, selection |
| vr-5 | F-SDK-61 Browser | Lenovo, Mac mini 2018 | SAMPLE > Browser, tap the address field (the dev state says "focused: (nothing)" for this field although the caret is drawn), `input text example.com`, Enter; Find field `domain`; Back (tap, the name "Back" is also the shell's), Fwd, Reload | Page loaded on both ("View 1: Example Domain"); Find highlighted `domai` of `domain`; Back/Fwd moved between example.com and example.org on the Lenovo. Text drawn with uneven spaces and joined words: KI-9982. `lenovo-v-browser.png`, `lenovo-v-browser-find.png` | links, downloads, permission bar, View 2, Mac mini screenshot |
| vr-6 | F-SDK-81, 83, 2901 Chat/assistant | Lenovo | SAMPLE > Notes, ask box, "Add a note: zz-assist-test" with no model; then pick lemonade-local Qwen2.5-VL-3B and ask twice | No model: "Problem: No chat model selected. Open Settings > Models ..."; with the local model a streamed answer came back (Stop shown); it described an `edit_file` tool and never called `add_note`, so no tool card. No note was added. `lenovo-v-chat-model.png` | tool card, approve, cancel |
| vr-7 | F-SDK-146, 149 Media (Audio) | Lenovo | Media tab | "The media player is not available here." as in the sample-real lane | everything with a player |
| vr-8 | F-SDK-7520 CLI Full, Lenovo | Lenovo | Settings > Appearance > Terminal (new screens) ON, Home, CLI, Full, Allow, Escape x5 about 0.4 s apart, then one more | After five the Leave button stayed; the sixth left (Full back). The setting was switched OFF again (CLI shows no Full). `lenovo-v-cli-full.png` | held physical key |

## Left clean
Lenovo and Mac mini 2018: no files kept, notes back to two, Terminal (new screens) OFF, Widget test bench OFF, both on Home. Camera answer "once" kept nothing. Chat model picker left on lemonade-local for the open session only.

## Rows
F-SDK-160 Test 50 -> 70, F-SDK-81 Test 50 -> 70 (notes in the rows). Notes only, no raise: F-SDK-83, 105, 101, 61. Not raised: Media rows (no player).

## Checks on a Mac


Both checks passed on a Mac (MAC_HOST 192.168.68.104): `iyakki-core --test feature_matrix` 5 passed; `iyakki-relcheck --test known_issues` 1 passed; `mcargo --retire` done. `migrate-impl-test.py` run: partial 2599 = docs/development/partial-ceiling.txt 2599.
