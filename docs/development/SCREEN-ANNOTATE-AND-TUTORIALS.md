# Draw on the screen, record a flow, make a tutorial video

Owner 2026-12-16: "a draw-on-screen option, exposed to chat and dev mode, so the agent can highlight things and do more; it can record a flow and create video tutorials." Lane `annotate`. Slice 1 is built (see the end); the rest is design with planned rows.

## 1. Screen annotations

**What the person sees.** A layer the shell draws above everything, including toasts and the keyboard-walk ring. It never takes input: a click goes through to the app below. The only things in it that take a click are a small chip, "Assistant is pointing", and its Clear button. Esc clears it too (Esc clears the shapes first; a second Esc does what Esc did before). The chip is drawn in a fixed place (top right under the DEV badge), so the layout never jumps.

**Shapes.** `highlight` (rounded box, pulsing colour), `arrow` (from, to), `ellipse`, `underline`, `label` (text with a pointer to the target), `step` (numbered badge 1 to 99), `spotlight` (dim everything except a region), `freehand` (2 to 256 points). Each has an `id` (given or `s1`, `s2`...; the same id replaces the shape), a colour, an optional caption, and `seconds`.

**Limits.** At most 24 shapes per person at once (a request that would pass 24 is refused whole, nothing is kept). Text 120 characters. `seconds`: 10 if left out, 1 to 120, 0 = until cleared; more than 120 is refused, not trimmed. Colours are token names only: `accent`, `success`, `warning`, `danger`, `info`, `light`; the shell maps them to the theme. A pixel value beyond 16384 is not a screen and is refused.

**Targets.** A pixel rectangle `{x, y, w, h}`, or a control name as `iyakki dev state` lists it ("Save story"). The name is looked up when the shape is drawn, every frame, so a control that moves takes the shape with it; a control that has gone is said ("there is no control named ...; the controls are ..."), not drawn at the old place. Exact name in any case first, then one control whose name contains the words; two matches are refused with both names. Arrows and freehand lines use points only.

**Protocol.** One store in the core (`iyakki_shared::annotate`, facet `annotate`: add, clear, list). The shell lists its person's shapes every frame, asks the core's controls list through the app-tool broker (`shell__controls`: JSON `[{name,x,y,w,h}]`), resolves names and draws. Shapes are per person; a locked screen or sign-out clears them.

**Who may call it.**
- Chat tools (the core's own, in `chat_annotate.rs`): `screen_highlight {target, label, color, seconds}`, `screen_annotate {shapes[]}` ask a card ("Let the assistant point at something on your screen?"); `screen_clear` and `screen_annotations_status` are free. Not-found, bad colour and the limits are answered before the card. "Allow for this chat" (ask once per chat run, like the browser card) and auto-allow under Hands-off or Trusted dev computer are planned (needs the approval-card choice list, not only Ask/Safe).
- Dev mode: `iyakki dev annotate add|clear|list` (signed requests, as `dev input`), so a scenario or an agent on a PC can point at a real device and then take `iyakki dev screenshot`. The screenshot includes the overlay, because it is taken from the shell's frame; `--no-overlay` draws the frame without it.
- SDK: an app may ask for shapes only inside its own window rectangle (read-only API: `ctx.annotate().highlight(local_rect)`; the host clips and refuses others). Skill text: "point, do not click".

**Audit.** Every draw writes `annotate.draw TOOL N shape(s) LABEL`, every clear `annotate.clear`. Nothing leaves the device.

**Failure texts** (examples): "there is no control named `Delete` on the screen; the controls are: ..."; "`pink` is not a colour; the colours are: accent, ..."; "the screen would show 25 shapes; the most is 24; clear some first (screen_clear)"; "no screen program is connected, so control names cannot be found; give a pixel rectangle instead".

## 2. Flow recorder

A flow is a dev-step scenario (`dist/devtest/steps/*.json`: tap, key, type, expect) plus a picture per step and the time between steps.

- **By the agent:** `iyakki dev steps FILE --record DIR` runs the scenario as today and also writes `DIR/flow.json` (the steps as run, with control names, the expects and their results, the time of each step) and `DIR/frame-NNN.png` (before and after the step, shown as one picture per step after the action).
- **By the person:** a "Record tutorial" button and the chat tools `flow_record_start` / `flow_record_stop`. Start asks a card; while it records the shell shows a red dot with the elapsed time in a fixed place; stop (button, Esc-held, or the chat tool) writes the same `DIR`. Nothing is recorded without the red dot. Inputs are taken from the shell's own pointer and key events (not from the Linux side).
- **Secrets:** a secret field (password, vault key, recovery key, API key: the same fields the client refuses, F-SDK-7532) is drawn as dots in every frame and its typed text is never written to `flow.json`; the step says `type (secret, not recorded)`. A step whose frame is the sign-in or key-entry screen is recorded without a picture. Frames are taken with `Gfx::capture_pm`, the one place that already masks shown secrets.
- **Where:** the person's files (Files app, folder `Tutorials/NAME`). Nothing is uploaded.

## 3. Tutorial maker

`tutorial_make` (chat tool, asks) and `iyakki dev tutorial make DIR --out NAME`: one segment per step: the picture, an automatic highlight on the control acted on (pulsing box from the annotation shapes, drawn by the same code), a caption from the step ("Tap Save story"), a step badge, a title card and an end card; optional narration by the local Kokoro voice if one is installed (else subtitles only). The step list is also written as `NAME.md` (numbered steps and the pictures).

**Format decision.** Output is a folder `NAME/` with the slides as PNG, `NAME.md`, and a small `index.html` player (no script from outside, plays the slides with their timing and audio) as the first delivery, because it needs no muxer and plays in the IYAKKI Browser. In-house MJPEG-AVI (`NAME.avi`: 10 to 15 fps, the JPEG encoder already in the repo, PCM audio from Kokoro, a muxer that is the mirror of the reader in `avimjpeg.rs`) is the second delivery in the same command (`--avi`); it plays in the Audio/Video app and embeds in the chat with `show_video` (F-CHAT-103, planned) when that exists. Reasons: no new dependency, permissive-licence rule (nothing to check), works offline, and AVI-MJPEG is the format the repo already decodes and so can test round trip.

## 4. How an app exposes tutorial steps

An SDK app may declare "tutorial steps" next to its tools: `{title, steps: [{say, target (control name), key?}]}`. The assistant then runs the steps with `screen_annotate` (point at the control, say what to do), or the recorder uses them as captions. An app that declares none still works: captions come from control names.

## 5. Privacy

Nothing is recorded without the red dot and a card; secret fields are dots and never stored; frames and videos stay in the person's files; nothing is uploaded; the assistant sees the status text, not the pictures, unless `screen_capture` is approved separately.

## 6. Built in this lane (2026-12-16)

Slice 1: `iyakki-shared::annotate` (model, palette, limits, validation, target resolution, store with time to live, status) and the four chat tools with audit, in-process tests on a Mac host with a fake screen. Not built: the shell overlay and chip (slice 2), `dev annotate` and the screenshot with overlay (slice 2), the recorder (slice 3), the tutorial maker (slice 4), the per-chat grant, the SDK API. Each is a planned row.
