# Hands-off: the fully automatic approval mode (owner 2026-12-02)

The owner's words: "Possible to change to fully automatic? With a better name?" and, on what it answers: "We can preselect secrets for the workspace and
allow those, teardown, start within the workspace namespace". Name chosen: **Hands-off**. The chip reads Ask first, Auto-approve safe, Hands-off.

## Why

Auto still asks for the always-ask list. A Haiku agent on the Lenovo and a Copilot agent on the Mac mini stalled for hours on cards for read-only commands (KI-3920,
fixed) and for file verbs and k8s calls inside their own workspace. Hands-off lets an agent work unattended inside the box its workspace gives it, and nowhere else.

## What Hands-off answers (and nothing else)

`iyakki_shared::toolpolicy::hands_off_answers`, with `HandsOffScope { secrets }` chosen beforehand for the workspace:

| Card | Hands-off |
| --- | --- |
| `k8s_teardown`, `k8s_delete` | yes: the k8s tools are confined to the workspace's own namespace (`<workspace>-dev`) by the tool itself, which refuses protected namespaces |
| a secret or vault tool | yes only for a secret NAME in the workspace's preselected list; any other name, or no name, asks |
| `rm`, `rmdir`, `mv`, `chmod` on paths inside the workspace | yes; an absolute path, `~`, `..`, `$`, `.`, `*`, `.git` or a long option asks |
| everything else on the always-ask list: outside the workspace, `sudo`, `ssh`, a shell told to run something (`bash -c`, `eval`), driver and firmware changes, publishing, flows, the registry clean-up | asks, as in Auto |

Hands-off acts as Auto where the workspace has no scope, where the agent may not use Auto (Settings, Agents, Allow Auto), and where the computer is not a trusted dev
computer. Every answer is audited as `extagent.hands_off <tool> answered by Hands-off` (names only, never arguments or secret values).

## Slices

1. **Done 2026-12-02 (F-IDE-38):** the policy and its tests, `Mode::HandsOff` in `livemode`, the external-agent bridge answering with the scope (`Gate::hands_off`).
2. **Built 2026-12-02, partial (F-IDE-39, screen F-IDE-41):** settings kept in the device folder (not in the workspace: the agent can write there), scope only on a trusted dev computer, chat tools `handsoff_status` / `handsoff_set`.
   Original text: the scope comes from the workspace: a Hands-off list in the workspace's settings (the secrets and a switch), set by a person; the run wires it into the gate
   only on a trusted dev computer (the existing trusted-computer switch).
3. **Built 2026-12-02, partial (F-IDE-40, core side F-IDE-42):** chip word, badge, chat tool word and the AI IDE chat; the core's embedded assistant does not offer it yet.
   Original text: the chip: the chat SDK's `ApprovalMode` gets Hands-off, the chat tool `chat_approvals_set` takes `handsoff` (asks, administrators), the built-in assistant's
   loop honours the mode the same way the bridge does.
4. A real run on a real machine: an agent runs a workspace task end to end with no card, and a card outside the box still appears. Manual `needed`.

## The app's own folder (owner decision 2026-12-16, lane handsoff3, F-IDE-38, F-IDE-165, KI-30200)

* Only Hands-off writes, reads and deletes without a card, and only inside the folder of the app the agent works in: the chat's own folder (`work/<person>/chat-<n>`) or an app root (`<home>/.data/<app>`, the layout and id rule of `iyakki-approot`). Every action is audited by tool and path (`extagent.chat_folder`, names only, never the content).
* Auto-approve-safe and every other mode ask a card for the same actions. The refusal of an empty or missing `content` before any card stays in every mode.
* A global location (outside the app's folder, for example the person's shared Files area), a `..` path, a vault, key or secrets path and every never-list call ask a card in Hands-off too.
* Another app's folder is never written directly: the call is refused (`strategy::other_app_folder`). A file goes to another app through that app's own tool (`app_open`, `tales_story_add` with a `path`), which asks by its own approval class.
* `delete_file` removes one file or an empty folder inside the write scope. It is on the always-ask list, so Auto never answers it; only the rule above does.
