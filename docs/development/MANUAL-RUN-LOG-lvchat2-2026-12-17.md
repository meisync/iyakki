# Manual run log, lane lvchat2, 2026-12-17

Machine: Lenovo 82WM (dev name lenovo-105), beta.1 image of 2026-12-17 (pack1216e or later; the pack label could not be read from the device), signed in as the admin account, Chat model Claude Code Sonnet through the bridge. Dev client: `iyakki dev --device lenovo-105`. Screenshots: `~/iyakki-work/lvchat2/shots/`.

Each step began with `dev state` (app Chat or Home) and used `dev input click "LABEL"` or `dev input text` into the message line only.

## F-SDK-3501 (agent switch)

1. Chat, New chat, click `Agent` (checkbox cleared). Prompt: "List my jobs with your job tools ..." Result: no IYAKKI tool offered (`ag-off.png`).
2. Click `Agent` (checked). Same prompt. Result: `job_list` ran, "You have 0 jobs." (`ag-on.png`).
3. Prompt: "Use your chat agent switch tool (chat_agent_set) to turn the agent off". Card "always asks: the app tool app_chat_chat_agent_set always asks" (`agset-card1.png`), Allow. Result: "The agent is off: the assistant only talks.", checkbox cleared (`agset.png`). Audit: `assistant.tool chat chat_agent_set approved by user`, `appdata.set admin chat agent`.
4. Agent on again, same prompt, Deny: "The user denied this action", the agent stays on (`agdeny.png`). In Strategy Auto the tool still asked (`autoagent.png`).

## F-SDK-3502 (Edit from chat)

1. `dev files push` of a one-line file to `Documents/lvchat2-edit.txt`.
2. Prompt: "Use your chat edit tool (chat_edit_open) to open the file Documents/lvchat2-edit.txt". Card, Allow. Audit `edit.open-from-chat Documents/lvchat2-edit.txt`, `app.open edit`. First call: Edit opened with "that file cannot be read" (`edit-open.png`, KI-34000); after Edit's files card was answered, the second call showed the file in the editor (`edit-open2.png`).
3. The test file was removed with `dev files rm`.

## Not raised, and why

- F-SDK-3500: `chat_approvals_set` (session mode, then handsoff) and the Strategy dropdown (Manual, Hands-off) ran; no safe tool that skips its card could be shown through Claude Code (KI-34002), so Test stays 70.
- F-SDK-1224 (BOARD tools): `board_view_status` is not offered to the model unless BOARD is open beside Chat; the second pane of the 50:50 layout did not open BOARD through `dev input` in the time given. Test stays 70.
- Hands-off write, read, delete in the chat folder: still asked two cards (KI-34001).

## Leftovers

Note `zz-lvchat2-auto` in the inbox (left by the `notify` tool); the Edit app now holds its "all your files" grant (answered during the run); empty chat work folders `chat-17975114*-N` under `/var/lib/iyakki/work/admin`. Test chats, the test story and both test files were deleted.
