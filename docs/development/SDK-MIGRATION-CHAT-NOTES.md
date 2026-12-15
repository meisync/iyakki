# Chat on the UI SDK: migration notes (2026-11-27)

Owner decision 2026-11-26: every app moves onto the UI SDK. CHAT is the fifth app after USAGE, CALENDAR, FIREWALL and RADIO, and the first one built on the SDK's `ChatView` and `ListView` together. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md) step by step. These are the findings, written from what was built and run.

Which "chat" this is: the older tile `iyakki-tile-chat` (F-WEB-53, a WASM tile for the browser tile host: one conversation at a time over the doors `chat.send`, `chat.models`, `chat.stop`, `runs.get`, `runs.list`, `clipboard.copy`, `clipboard.paste`). It is **not** the usual CHAT screen of the shell (`apps/chat.rs`, thousands of lines: chat list, approval modes, documents, editor, agent). The SDK app is the tile's scope; as the person's choice in the shell it replaces the usual screen, so it is deliberately limited (see "What the shell port cannot do yet").

## What was built

| Piece | Where |
|---|---|
| The app `ChatApp: UiApp`: a header (name, what the conversation is doing), a flow of buttons (New, Earlier or Close, Copy, Paste, File, No files, Tools), the lines being typed for tool names or a file, and the conversation, which is the SDK's `ChatView` (transcript, message line, Send and Stop, the approval card, Model and Role) or, for Earlier, a `ListView` with its search filter | `crates/iyakki-app-chat/src/lib.rs` |
| The port `ChatDeskPort` (what the app needs besides the conversation: a conversation port per conversation, the person's runs, what goes with the next message, the copy slot) and its in-memory port `MemChatDesk` (a scripted assistant shared by its clones, runs, a clipboard, a log of every call, refusals) | `crates/iyakki-ui-sdk/src/chatdesk.rs` |
| Two small additions to `ChatView`: `open()` (so Model and Role show before the first message) and `send_action()` (so an app can do something just before a message goes) | `crates/iyakki-ui-sdk/src/chatview.rs` |
| The shell's port over the core's assistant facet (the existing `CoreAssistantPort`), the person's recorded runs (`cx.runs()`) and the shell's copy slot | `crates/iyakki-apps/src/apps/chat_sdk.rs` (`CoreChatDeskPort`) |
| The shell tile `ChatTile` and the person's choice (`chat` is the fifth id of `iyakki_shared::sdkapps`, set by the chat tool `display_sdk_apps_set`) | `crates/iyakki-apps/src/apps/sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app chat` (scripted assistant, three earlier conversations, a copy slot) | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |
| The app's own chat tools (below) | `tool_specs()` in the app |

The old tile (`crates/iyakki-tile-chat`) and the usual screen stay in the tree and stay the default.

## Reused, not copied

The conversation is not written again: the transcript, the message line, Send and Stop, the approval card and the model and role choice are `ChatView`; the model, the tools, the approvals and the audit are the core's assistant facet behind `AssistantPort`. The earlier conversations are `ListView`. The old tile's own rules (at most three files, at most eight tool names of letters, digits and underscores, the words of the two refusals) are the app's, and `tests/parity.rs` checks `tool_names_of` against the old tile's on a table of lines.

## How the list is used, and the key conflict

The earlier conversations are one `ListView` (`Select::Single`, search over the first words and the status). A row's id is its index. Enter or a tap on a row opens it (`ChatDeskPort::open_run`). The list swallows every printable key for its filter, which would be a conflict in the conversation (the message line must get the keys), but it never meets it: the list is only on screen when the conversation is not (the Earlier button toggles between them), and in the list there are no one-letter commands. So the filter takes the keys at once; Esc clears the filter first and closes the list second (the radio had to give the filter its keys only after `L` or a tap because it has one-letter commands; the chat has none). The reverse conflict is the message line: while it has the keys every printable key is its text, so `y` and `n` answer the approval card only because `ChatView` takes the focus off the line when a card appears; the app gives the line the keys back when the card is answered (`settle`).

## The chat tools (every switch has a tool, or a row says which is missing)

Declared in `tool_specs()` (and handed to the shell by `UiApp::tool_specs` / `UiApp::run_tool`: the person's assistant then offers them as `<app>__<tool>` while the app is open, D-APPTOOLS-01), run by the app through the same functions the buttons use, with `ask = true` for everything that changes something (the core shows the card and writes the audit line):

| Screen control | Tool | Asks |
|---|---|---|
| Tools button (all, read, none, pick + names) | `chat_tools_mode_set` | yes |
| File, No files | `chat_attach`, `chat_attach_clear` | yes |
| Copy | `chat_copy_answer` | yes |
| Paste | `chat_paste` | yes (it reads the person's copy slot) |
| (what goes with the next message) | `chat_options` | no |
| Earlier (the list) | `chat_earlier_list` | no |
| Model and Role | the chat view's own; not an app tool | n/a |
| Send, Stop | the conversation itself | n/a |
| **New** and **opening an earlier conversation** | **none** | F-SDK-310 |

New and Earlier-open replace the conversation the tool is called in; offered as app tools they would pull the session away from the call that is answering. They need a tool of the agent (outside the conversation) that tells the shell's tile, which is F-SDK-310.

## Parity with the older tile

**Same, by test (`src/tests.rs`, `tests/parity.rs`):** thirteen of the old tile's fourteen tests are ported one by one onto `Host` and `MemChatDesk` (a message goes once and the answer follows; a question is shown and never answered by the app; typing limits and New; Earlier lists and reads again, and its empty and refused cases; a refusal is one red line and the message stays; long conversations scroll and nothing is wider than the pane; the model choice; Stop only while an answer comes; the tools choice goes with the message and wraps around; files, at most three, sent once; tools picked by name; copy and paste and a refusal that loses nothing). The fourteenth (headings, bullets and code drawn as such) cannot be ported, see below. The old tile and the app are driven with the same scripted service (the tile's own doors) and the same inputs, the app through a test-only bridge that implements the desk over those doors: the same `chat.send` payload for every choice (plain, a model, tools read, none, pick with names, two files), the same answer and words when it is over, the same `chat.stop` payload, the same `runs.list` and `runs.get` payloads for Earlier, the same refusal sentence with the message kept, the same `clipboard.copy` payload (`answer: it is noon\nand sunny`) and the same pasted text, the same reading of tool names, and only the declared doors used by both.

**Differences (closed = decided and tested; open = a gap with a row):**

| Difference | Why | Open? |
|---|---|---|
| A question for the person has Allow and Deny buttons (and `y` and `n`) on a card in the conversation; the old tile only said "Answer the question in the approvals list" and never answered. Nothing but the person's `y`, `n` or a tap on a button answers (tested), the words and the audit are the core's. | `ChatView`'s card. | Closed, decided by the SDK component (the owner may want the old rule back) |
| The model is two buttons, Model and Role, that cycle the choices (old: one "model:" line). After a choice the cycle never goes back to "default" (the machine's own model); the old line wrapped around to it. | `ChatView` cycles `(i + 1) % len`. | Open (F-SDK-311) |
| An answer is plain lines: no bold headings, bullets or monospace code, the marks are shown as written. | `ChatView` draws plain text. | Open (F-SDK-311) |
| The Up and Down buttons are gone: the wheel, and Up and Down with the line focused, scroll the conversation. A touch screen has no scroll buttons. | `ChatView` has no scroll bar. | Open (F-SDK-311) |
| Ctrl+C and Ctrl+V are the buttons Copy and Paste (Paste is new). | `UiKey` has no modifiers (calendar notes, F-SDK-227). | Open (F-SDK-227) |
| The conversation is read through the port on the heartbeat: every third tick while an answer is coming (about ten times a second), the old tile every two seconds. | `ChatView`'s own pacing; the SDK has no per-port refresh interval (template gap 8). | Open (F-SDK-311) |
| Earlier lists up to 40 conversations with a search filter (old: 12, no filter); an opened conversation that is still running is not followed (the old tile polled it). | The list widget. | Closed (the filter), open (following a running one, F-SDK-311) |
| Control names: Tools shows `Tools: all`, the file button `File`, the answer button `Copy`/`Copied`; the lines for tool names and files have buttons (Use these tools, Cancel tool names, Add this file, Cancel file) so a touch screen needs no key. | Names are checked to be unique and a touch screen needs buttons. | Closed |
| The buttons flow onto more lines on a narrow pane; at 360 wide there are two rows. | Size classes. | Closed |
| The empty conversation says "Ask something, or give the assistant a task in this app." (old: "Type a message and press Send."). | `ChatView`. | Cosmetic |
| The header word (`running`, `completed`, `failed`, how an earlier run ended) is worked out from the view (old: the service's status). | The view does not carry the service's status. | Closed |
| A WASM tile and a `chat` namespace in the browser tile host (old: the tile is the WASM module; its `wasm32_guest.rs` test in the real sandbox is not ported). | Needs a `CoreChat` in `iyakki-sdk-tile`, a core arm and the capability. | Open (F-SDK-312) |
| Colours, fonts and radii are the Look's (old: the tile palette). There is no picture of the old tile beside the new ones: its display list is the tile ABI's and cannot be rasterised outside the wasm host here. | The SDK allows no colour literal. | Accepted |

## What the shell port cannot do yet

`CoreChatDeskPort` is honest about the core: the assistant facet takes no "tools mode" and no files for a message (`SessionConfig` has app tools, context, model and role only), so a message with the tools mode `read`, `none` or `pick`, or with files, is refused with one sentence ("This window cannot yet limit the assistant's tools or send files with a message...") and stays in the line. The conversation, the model and role choice, the approvals, Earlier (the person's own recorded runs, read again as lines) and Copy and Paste (the shell's copy slot) are the real thing. The old tile reached those two options through the browser tile host's `chat.send`, a different path. The facet call is F-SDK-312.

The conversation name of the app is made unique per run of the app (`chat-<seconds>-<n>`): the core keeps a conversation by name and would otherwise hand an old one back at the next start.

## What the SDK lacks (found by Chat)

1. **A per-view "send" hook.** `ChatView` takes the message from its own line; an app that must tell its port what goes with the message needs to see the Send action first, so the view now exposes `send_action()`. A `before_send` callback in the view would be cleaner (F-SDK-311).
2. **Formatted answers** in `ChatView` (headings, lists, code) and a scroll bar.
3. **A choice that can go back to the default** (Model, Role).
4. **A way for the app to reset a view** (a new conversation builds a new `ChatView`; the transcript of a read-again run is put into `entries` by hand).
5. **A refresh interval owned by the host** for a port that is read by polling.

## Where it ran (2026-11-27, this PC)

See the report that came with the commit and the Test columns of F-SDK-300 to F-SDK-302: the numbers there are from the run, not from this file. Not run: a screen or a device, a real model, the browser preview in a browser, the Settings page (no row; the chat tool only).

## Update 2026-11-29 (lane O): what closed, what is still planned

The "Open" lines of the table above, and the gaps listed under "What the shell port cannot do yet" and "What the SDK lacks", are closed as follows. The rows are F-SDK-311 (the view), F-SDK-312 (the core and the tile), F-SDK-313 (the keys) and F-SDK-1704 (what the usual screen shows).

| Gap | Now |
|---|---|
| Headings, bullets and code drawn as such | `chatmd` (parse, layout, draw one line) and `ChatView`: headings (three sizes, bold), bullet and numbered items with a hanging indent, fenced code on a band in the monospaced style, `**bold**` and `` `code` `` spans. The person's own words and the tool notes are drawn as written, and an unclosed mark is shown as written (an answer that is still coming never loses a character). The transcript the person copies is the model's text. |
| A scroll bar or buttons for a touch screen | A thumb at the right edge when the conversation is longer than the pane, and a Newest button (finger high) while it is scrolled back; Page Up, Page Down and End scroll with the keys. |
| A `before_send` hook | `ChatView::set_before_send(hook)`: the hook gets the text and may refuse it with a sentence (shown like any refusal, the text stays). The Chat app itself still wraps `send_action` (F-SDK-3505). |
| Following an earlier conversation that is still running | The Chat app reads an earlier run again every 20 heartbeats while its record says `running`, and writes down how it ended when it has (`follow_run`); `AssistantPort::running` lets a port that knows say that a resumed session is still going. |
| A refresh interval owned by the host | `ChatView::set_refresh(busy, idle)` and `AssistantPort::refresh_ticks`: a port's own pace wins over the host's, never under one tick. |
| Files with a message and the tools mode in the shell | `CoreChatDeskPort::prepare` reads each file through `core.files().read_text` and hands the conversation port context items (`File: a.txt`, the file's own name); the tools mode is the reserved `iyakki.tools` item. Only when they changed since the last message; a refusal of the core is shown as its sentence and the message does not go. |
| A `CoreChat` port, the wasm32 export, the tile | `CoreChatDesk` in `crates/iyakki-app-chat/src/core_port.rs` (the app crate, like the calendar, rag and usage tiles), `guest.rs`, the committed `tile.wasm` and `tile.wasm.sha256`, served by the agent as the tile `chat-sdk` (the older `chat` tile keeps its id). The conversation, the earlier runs, the copy slot and the files are the host's existing `assistant`, `runs`, `clipboard` and `home` doors; no `chat` arm was needed. The names of the app's conversations in the tile are `chat-N`, so a page that is loaded again finds its conversation. |
| Ctrl+C, Ctrl+V and the other keys; hover | The app asks for every key (`wants_all_keys`) and for hover: Ctrl+C copies the answer, Ctrl+V pastes, Ctrl+N new chat, Ctrl+P the model chooser, Ctrl+W the list of chats, Ctrl+D My documents; the list of chats lights the row under the pointer. |
| What the usual screen has and the SDK Chat did not | My documents and Read aloud (chips, tools `chat_documents_set` and `chat_read_aloud_set`, both ask; `chat_switches` reads), and the age and the tool calls of each saved chat. Offered only where the desk can do them: the shell does both, the tile neither. |

Built since (2026-12-03, rows in FEATURES.md): Approvals (F-SDK-3500), Agent on or off (F-SDK-3501), Edit (F-SDK-3502), the microphone in the shell (F-SDK-3503; the browser tile has no microphone door, F-SDK-8301), the app on the view's hook (F-SDK-3505), and My documents and Read aloud in the browser tile (F-SDK-3504: the narrow `rag.passages` door and the `voice` domain; the sound plays on the computer). Not yet: attach a picture (F-SDK-9935), which is why the default is not flipped and the old tile is not deleted (F-SDK-3506, the owner has agreed to the deletion once nothing is lost). What ran: the core-side tests ran on a Mac against the real embedded assistant and a real `Services`; the chips and screens ran against in-memory ports; no real model, voice, microphone or device.

Where it ran: on a Mac (aarch64 macOS), with the in-memory ports, a fake core and a scripted core in the real wasm sandbox; the Test columns say what was run. Not run: a real device, a browser, a real model, a real voice.
