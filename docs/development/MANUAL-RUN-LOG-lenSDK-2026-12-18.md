# Manual real-run log, lane lenSDK, 2026-12-18

Machine: Lenovo Legion Pro 5 `lenovo-105` (82WM, 2560x1600, image 0.1.0-beta.1 built 2026-12-18), `dev` client from the paired computer with the Trusted dev computer switch on; `dev state` read before every input. Screens were kept outside the repository and are not part of this log. Everything changed was put back (Look to My look, volume to 90, Store view to Flat, Voice text cleared, Cameras card answered).

| Id | Row | Steps | What was seen | Not covered |
|---|---|---|---|---|
| len-1 | F-SDK-814 | Settings > Appearance, Look Material dark; `input move` over the Line height row, away, then `press` and `release` outside | row colour rgb(33,31,38) at rest, (49,47,53) under the pointer, back to (33,31,38) after leaving; the same moves in My look drew nothing | press ripple apart from hover, focus veil, touch |
| len-2 | F-SDK-806 | Look Neon HUD, Settings > Appearance | outlined, glowing cards and rows in the accent | gradient fills of primary and danger rules, easing over time |
| len-3 | F-SDK-813 | Look Material dark and Material light, Store > Installed, Settings > Appearance | outlined segmented tab bar, pill chips, underlined search field, tonal Open buttons, filled switches, tonal selected card | a golden per control, app bar, menu items, slider |
| len-4 | F-SDK-8915 | CAMERAS: Deny, Show, Allow just this once, Close, Show, Deny | card names the real camera; Deny audited `cameras.consent cameras denied`; the allowed view drew the live room picture with the Live sign; the next Show asked again | the refusal with the dev switch off (owner's switch), Snapshot (not pressed) |
| len-5 | F-SDK-3604 | VOICE Read aloud: type, Start reading (twice), Dictate page looked at | audit `voice.read 44 characters with settings`; the `koko` process grew while the text was made; page kept `Ready to read` | hearing the sound, the card's pcm status, Start recording (microphone) |
| len-6 | F-SDK-3702 | Settings > Clusters > Logs, drag, finger drag, Ctrl+A, Ctrl+C | `Copied 83397 characters.`, whole log highlighted; drags drew nothing | pointer drag selection, double click, long press |
| len-7 | F-SDK-4801 | GIT > Hosts | connection `amd-pc` with a muted test dot and `not tested` | green and red dots (the connection was not tested) |
| len-8 | F-SDK-9303 | CHAT > Jobs chip, Log on a job, chip again | three real finished jobs with Log and Dismiss; the Kokoro job's log drawn | Dismiss, a running job and its stop |
| len-9 | F-SDK-443 | Settings > Sound, IYAKKI volume: drags, taps, click | slider ignored drag and track tap; Decrease tap worked once, then not; click on Increase worked (KI-42100) | a real touch screen |
| len-10 | F-SDK-8623 | Store > Installed > My groups: held finger and mouse drags | finger: no order change; mouse: opened the details (KI-19100) | a second group, a drop between groups |
| len-11 | F-SDK-326 | RUNS > a record: mouse and finger drags, Ctrl+A | drags drew no selection, Ctrl+A highlighted the line | the fix of lane/fix222 (not in this image) |

Found: CAMERAS has no Manage cameras button on the device (KI-42101); a failed RUNS record `Claude Code could not be started: Argument list too long` (KI-42102).

Skipped because they need a person, an owner-held switch or hardware this machine lacks: touchpad and touch screen (F-SDK-26, F-SDK-440 real finger), the microphone steps of F-SDK-1042 and F-SDK-7701, camera sound (F-SDK-7907, the camera microphone), the Trusted dev switch off (F-SDK-8915 refusal), the Startup disk page action that changes the firmware boot order (F-SDK-7502), USB attach (F-SDK-2464), a cloud login (F-SDK-5901), Wi-Fi and sharing changes (F-SDK-3300).

Mishap: `input text 'Appearance'` was sent while the app was Home; on Home letters are shortcuts, so `p` opened the Power menu. A paired computer cannot answer a power card by design, so it stays open until a person presses Cancel on the machine (nothing was confirmed).
