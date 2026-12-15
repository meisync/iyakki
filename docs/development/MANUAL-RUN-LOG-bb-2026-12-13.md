# Manual real-run log, lane realrun-bb, 2026-12-13 (LAB and TALES rows)

Recipe as in `docs/development/MANUAL-RUN-LOG-2026-12-13.md` (the lead's log; it is not on this branch). Evidence: `~/iyakki-work/bb-run/` (screenshots, saved pictures, `d.sh` wrapper). No scenario can type the key, so the scenario for F-SDK-3122 says a person sets the provider up first.

## Setup (Lenovo 82WM, dev name lenovo-105, image alpha.12, live core of lane ai, live UI of lane af, no new patch added, no build)
1. Lab server check: keyed `GET /api/v1/models` answered HTTP 200 in 0.06 s (a call without the key gives 401).
2. Settings (key `s` on Home, `dev state` showed Settings with the search field focused), Models, `+ Add provider`: name `lab-lemonade`, type `Lemonade`, base URL `http://192.168.68.100:31435`, API key typed ONCE from line 5 of the owner's file inside one shell substitution (never printed), Save, the card `Send the key over plain http on your home network?` appeared, Allow. (Two earlier saves with type Auto-detect and a mis-typed URL were refused or reached nothing; nothing was stored.) Test: `connected in 49 ms, 6 model(s) available`. Chat model set to `lab-lemonade / qwen3-8b`.
3. Restore at the end: lemonade-local switched off for the TALES run and on again; provider `lab-lemonade` removed (`Removed provider`), chat model back to `none selected`; the story made for the run was deleted. Left behind on the device: two saved pictures in /home/admin/Pictures (`lab-SDTurbo-690233692.png`, `lab-SDTurbo-2754528256.png`); the vault entry of the key was not looked at after Remove.

## Entries
| Row | Result | What was done | What was seen | Not covered | Evidence |
|---|---|---|---|---|---|
| F-SDK-3122 | 70 to 100 | LAB, Picture (remote SD-Turbo): made pictures, Copy words, Ctrl+V into the words box, Copy log, Clear log with three entries | audit `lab.copy 77 characters`, `lab.copy 482 characters`, `lab.log.clear 3 lines`; the paste doubled exactly the copied words; box said `No call has been made yet` | nothing of the claim | lab-pic1.png, lab-cleared.png, the audit read from `dev logs --system` |
| F-SDK-9946 | 70 to 100 | TALES, qwen3-8b wrote `The Tiny Red Lighthouse` (kids, bedtime, short); Make pictures with lemonade-local on, then with it off Redraw 1 | first the machine's own SD-Turbo failed (`HTTP 500: Failed to load model 'SD-Turbo'`), the cartoon was drawn and the sentence said so; then `Picture 1 was drawn again with SD-Turbo.` with a real picture above the title, `1 picture for 2 paragraphs: 50%`, list `drawn, SD-Turbo`; audit `story.pictures ... 1 cartoon`, `story.picture.redraw` | other picture models (one allowed) | tales-pics.png, tales-redraw.png |
| F-SDK-7423 | stays 70, Manual failed KI-9920 | LAB Picture, Options 1024x1024, Generate, Save | HTTP 200, 2.2 MB, 1.0 s, log line, saved PNG is 1024x1024 (2294500 bytes), but the page drew no picture and the strip showed only two thumbnails | | lab-1024.png, lab-1024b.png, lab-1024c.png, lab-1024x1024.png |
| F-SDK-7425, 916, 1062, 3121, 3111, 7422 | stay 70 | the same LAB and TALES run: model chooser, consent card once per session, 3 pictures 0.3 s each, Older and Newer, Save (real 512x512 PNG), Reuse and New seed, five looks, Options form, Vision From a file with Browse | Browse said `Browsing files is not available here` (KI-9460); the story page drew picture, cover, coverage line and picture log | WASM tile route, Stop while a call waits (calls too fast), Vision with a model (local vision blanks the screen, KI-9463), camera, screen source, sound | lab-consent.png, browse.png |
| the other rows (1060, 1061, 3120, 1063, 967, 1101, 1103, 3110, 7450) | not raised | only noted | see each Notes | one picture model only; no ffmpeg or vision model used; chat tools not driven; sound needs a person; WASM tile not run | |

## Faults found
KI-9920 (1024 picture not drawn), KI-9921 (screen stopped answering about 15 s during a failing local picture call in TALES; same family as KI-9533/9540). During the healthy remote LAB calls the screen never stopped.

## Person's steps left (cannot be done by dev input)
Hearing the saved sound and the read-aloud (F-SDK-967, 3111, 7450); finger and pinch gestures; the sentence lit while a story is read.

## Scenario
`dist/autotest/scenarios/F-SDK-3122.scn` (target real hw:lenovo, needs the provider set up by a person); not run (the runner refuses while the gate runs).
