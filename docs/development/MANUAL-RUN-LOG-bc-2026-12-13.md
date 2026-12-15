# Manual real-run log, lane bc (CHAT, VOICE, LEARN rows), 2026-12-13

Machine: MacBook Pro 14,1 (dev name mbp-14-1, image beta.1, core of lane ah, UI of lane ak), no Bluetooth, no reading voice and no speech-to-text installed. Dev client as in MANUAL-RUN-LOG-2026-12-13.md. Lab server: Lemonade at the AMD PC, keyed `GET /api/v1/models` answered 200 in 5 ms; one chat model, qwen3-8b. Evidence: ~/iyakki-work/bc-run/ (screenshots s-*.png, helper d.sh).

## Setup and restore
- Settings > Models > + Add provider: name `lab-lemonade`, type OpenAI-compatible, base URL `http://192.168.68.100:31435/api/v1` (the field starts with a preset text: empty it with End plus Backspace first), key typed once from the owner's file in one shell substitution (the field shows `[hidden]`), default model qwen3-8b, Save, Allow on the plain-http card, Test (`connected in 120 ms, 10 model(s)`), Chat model (lab-lemonade) > qwen3-8b. In Chat the model chooser: Model chip > lab-lemonade > qwen3-8b.
- Restore done: the test chat deleted (Delete chat, then the `Delete this chat?` confirm), the provider removed (`Removed provider lab-lemonade.`, chat model `none selected`, which also removes its key), the test file Documents/bc-note.txt removed, the Chat `Tools` chip back on `all`. No dev patch was added.
- Slip: one text was typed after reading `dev state` showed the Edit panel closed; it landed in the chat's own message line (a focused field), nothing was sent, and the line was cleared. Rule kept after that: read the field name on the screenshot, not only `focused: a text field`.

## Entries
| Row | Result | How it was run | What was seen | Not covered | Evidence |
|---|---|---|---|---|---|
| F-SDK-7700 Assistant proposal marks | 70 to 100 | Voice > Dictate, transcript typed (the microphone has no speech engine); Shorter, and Send instruction `Only delete the repeated words. Do not add or change any word.`; then Apply and Undo | Transcript `send me the the report report now` gave the proposal `send me the report now` with `Words were only taken away; nothing is marked.` and no colour. Transcript `Please send me the report the report now now please.` gave `...report now.` with `now.` coloured and underlined (punctuation counts as a different word) and, in the 12-12 run, added words coloured, legend line, transcript unchanged until Apply; Apply replaced the transcript, Undo brought the old words back | A text made by speech | s-7700-takeaway3.png, s-7700-takeaway2.png, s-7700-applied.png, s-7700-undone.png |
| F-SDK-3502, F-SDK-7417 Edit from chat | stay 70 | Chat > Edit chip, path field: `../etc/passwd`, then `Documents/bc-note.txt`; then the model asked to open the file and to call `chat_edit_open` | One-sentence refusal `That is not a file name the editor can open.`; the Edit app opened the file (`Opened bc-note.txt.`), audit `edit.open-from-chat Documents/bc-note.txt`, `edit.open`. The model used `edit_file`, `list_dir`, `write_file` (cards shown, Deny pressed: `assistant.tool chat edit_file denied by user`), never `chat_edit_open` (KI-9941) | The chat tool and its card, Ctrl+E, symlink, folder, hidden, missing and large files, the browser tile | s-edit-bad.png, s-edit-ok.png, s-edit-opened.png, s-tool1.png, s-tool3.png |
| F-SDK-3500, 3501, 7416 approvals, agent | stay 70 | Looked at the Chat screen and its chips | No `Approvals:` or `Agent: on/off` chip (KI-9940); `Tools: all/read/none/pick` cycles | The modes, the tool asking in every mode, the kept mode | s-chat0.png, s-chat1.png |
| F-SDK-1051, 3607, 7480 Dictate | stay 70 | Dictate page, Record | `No speech-to-text is set up...`, Not recording | Any transcription, level, limit, Keep listening, Correct my wording | s-rec.png |
| F-SDK-965 Read aloud | stay 70 | Voice page | `No voice` | Any reading | state text |

## Not run, and why
Rows 3605, 7481 (recorder), 3606, 7482 (My IYAKKI), 3503, 7418 (Chat dictation), 9936 (picture attach), 964, 1041 (LEARN): no run on this device in this lane (recording and listening need a speech engine and a person; the lab server lists Whisper-Tiny and kokoro-v1 but the one-model rule of the lab was kept; LEARN needs a model-written plan and a lesson, not started). A person's step: speak to Dictate and Chat once a speech engine is installed.

## Scenario
dist/autotest/scenarios/F-SDK-7700.scn is a human-schema scenario for the take-away-only proposal (the machine runner has no lab server verb).
