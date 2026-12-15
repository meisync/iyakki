# Notes: the `tool_wraps` accessor (ToolWrapFacet::linux_appimage_tools) in the UI/core split

Read 2026-11-30 on release/alpha.12. Result: outcome (c), neither "dead code" nor "missing in the core". Nothing was changed in code.

## Who calls it

Two callers in `crates/`:

1. `crates/iyakki-chatrun/src/apps/tool_chain.rs:106-110` builds the account's tool chain in the CORE (`cx.agent.tool_wraps().linux_appimage_tools(...)`
   around the chain, with `cx.services`, the session policy and an audit closure). The prompt rule is added in `core_run.rs:148`. So the core ALREADY offers
   `linuxapp_image` to the assistants it runs (chat and app assistants), with the same ask-every-time rule from `iyakki-agent/src/linuxappimagetools.rs`.
   The screen program never builds a model tool chain for it.
2. `crates/iyakki-shell/src/shell_linux.rs:272`, the button "Make an image app" of Linux apps (`LinuxAction::ImageFromRoot`, `brandmenu_linux.rs:416`).
   It wraps `NoTools` just to reuse the tool's checks and card: `tools.refusal(...)`, `tools.preview(...)` (the approval card), then `tools.call(...)`
   after the person confirms. No model is involved. It runs in the screen program through `iyakki_apps::agent()`, which is `RemoteAgentApi` there.

## What happens in the split today

`RemoteAgentApi` leaves `tool_wraps` at the quiet default (`facets_b2.rs:225`: returns `inner`). With `inner = NoTools`, `refusal` and `preview` answer nothing,
the card falls back to "Make the image app." and `call` answers "no tool called linuxapp_image". The button is therefore dead in the screen program (KI-1097),
and the golden entry `Dead` in `agent_facets_quiet.rs:34` is truthful. The reason text in it ("the tool list must be served first") is not quite the cause:
the wrapper is not on any model's path; it is on a button's path.

## Why this is not outcome (a) or (b)

* (a) is wrong: the screen's wrapper is not dead code. A page (the Linux apps button) calls it and its result drives a real action (an image app is written).
  Making the call a no-op would leave the button permanently refused or empty, and the golden would then be "not needed" while a page needs it.
* (b) is not needed: the core already has the tools in its chain; adding them again would double-wrap.

## What the right fix is (not done: it is a new served object, a design decision)

The button must stop running the tool in the screen. The pattern of `served_exec.rs`: a core object (for example `core_linuxappimage`) whose calls first run
`acting(reg)?`, then the administrator rule, then the real `LinuxAppImageTools` (built in the core from its own services, policy and audit), with three
word-only calls: `check(archive, name, port, licence, command) -> Option<refusal>`, `preview(...) -> card text`, `run(...) -> said`. The screen sends words only;
the core keeps the confirm step (the card stays: the screen shows the card text from `preview`, and `run` is only accepted after the screen sends the confirmed
form; to keep "asks every time" honest, the core should issue a one-time card token in `preview` and require it in `run`, otherwise a compromised screen could
skip the card). That token is the decision I stopped on: it changes the approval contract between screen and core, and the hand-off says to stop and ask.
After it is served, `tool_wraps` goes to "not needed, the core owns it" only if the shell no longer calls it; or keep the accessor and serve a
`RemoteToolWraps` that answers via the core object. The shell test `the_archive_button_goes_through_the_same_checks_as_the_chat_tool...` (shell_linux_tests.rs:179)
and the real-socket test pattern of `remote_exec_real.rs` would cover it (Linux only).

## What ran

Nothing: reading only. No test was run; the golden test is unchanged and was not run.
