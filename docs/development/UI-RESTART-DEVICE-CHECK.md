# Seamless restart of the UI program: design and device check (F-SPLIT-60, F-SPLIT-61, KI-50700)

Owner decision 2026-12-20: a restart of the UI program (`iyakki-ui`) must be seamless, like the core's live restart, and must never be able to hang the
machine. Written and tested with a fake card and real child processes only. **Not run on any device yet**: the steps in section 4 are the proof.

## 1. What went wrong (Lenovo lenovo-105, 2026-12-21 00:12:29, kernel log boot 76ebbef9)

A live push of a new `/usr/bin/iyakki-ui` froze the machine; the owner had to restart it. Two pushes earlier the same day went through. The kernel log
ends in the middle of a line (`power:`), right after the boot display sequence had been run a second time. Until this change one restart of the UI program
made **four display changes**:

| Step | Who | What | Log line |
|---|---|---|---|
| 1 | old program, on stop | every CRTC switched OFF, buffers removed, mastership dropped (`Kms::teardown`, `RealDrm::drop`) | `amdgpu ... DMCUB error` came in this second, before `service.stop ui` |
| 2 | kernel | last close of the card: the kernel puts its own framebuffer back (a mode set) | none |
| 3 | new program | boot screen on `/dev/fb0`: console check, a frame written, `FBIOPAN_DISPLAY` | `splash: drawing on /dev/fb0`, `fb: FBIOPAN_DISPLAY done` |
| 4 | new program | card opened, `SET_MASTER`, a mode set per output with a black frame | `shell: 1 displays driven by the shell through /dev/dri/card1` |

The start of the program did not know whether it was the first start of a boot or a restart: `iyakki-ui` always began with `BootScreen::start`, and the
supervisor (`iyakki-core`, `uiprocess` + `helpers::supervise`) restarted it with the same command after a push and after a crash.

## 2. The quiet restart

| Piece | Where | What it does |
|---|---|---|
| Report and marker | `iyakki-core-local/src/dispdev/handover.rs` | The UI program writes `/run/iyakki/ui/display` (pid, card, descriptor, first frame) and leaves `/run/iyakki/ui/display-up` at its first frame. Both are memory: a real boot starts without them. |
| Start kind | `iyakki-core/src/uiswap.rs` `start_kind`, `Seamless::launch`; `helpers::supervise_prepared` | Asked before EVERY start (first, crash restart, live push). No marker: boot start, the old command. Marker: `--quiet-start`, and with a kept card handle `--drm-fd N --drm-card PATH`. |
| Kept card handle | `uiswap::Keeper` (`pidfd_getfd`) | The supervisor keeps a duplicate of the program's card handle: the same open file. When the program ends or crashes the file lives on, so the mastership and the last picture stay and the kernel does not put its own framebuffer back. The next program inherits that file: one file, one master, at no time two programs that both hold the screen. |
| Old program, on stop or crash | `iyakki-shell/src/backend_kms.rs` `Kms::leave_picture`, `Drop` while panicking | No CRTC is switched off, no buffer removed, mastership not dropped. |
| New program | `iyakki-ui-bin` `BootScreen::for_start`, `backend_kms::maybe_run`, `Kms::open_with(.., take_over)` | No boot screen, `/dev/fb0` not opened (on a machine driven through the card), no pan, no console call. A CRTC that already runs the planned mode is taken as it is: no mode set, the first frame is a page flip. The old program's buffers are removed after three of our own frames on every output. A CRTC that is off or runs another mode gets its mode set, with a line saying why. |
| Health and way back | `uiswap::Swap` in the watch thread of `iyakki-core/src/main.rs` | After a live push the new program must report its first frame within 20 s (the core's own live-restart limit); otherwise it is stopped and the program it replaced is started again, also quietly. |
| No hang in the supervisor | `uiswap::bounded` | Each display step of the supervisor (taking the duplicate, closing a kept handle) runs on a worker with a 5 s limit and writes `display step: ... begins` BEFORE it starts. A step that never returns is logged and left behind; the supervisor goes on. |
| Evidence | shell and core | A `display step: ... begins` line is written before every mode set, card open, take-over, console check and pan, so a freeze leaves the step it was in. |
| Way back to the old behaviour | kernel parameter `iyakki.uiswap=off` or the file `/etc/iyakki/ui-swap.off` | Every start runs the boot display sequence, as before. For comparing on a device. |

On a machine that draws on the framebuffer device (no card driven by the shell) there is no card handle: the quiet start skips the boot screen, the
console call and the first pan, and writes its first frame in place.

**What this is not (honest limits).** The old program is stopped BEFORE the new one starts; it does not stay interactive while the new one warms up.
Its picture stays on the screen (frozen) until the new program's first frame, and input is not served for that time (about the start time of the program).
"Retired only after the first frame" is true of the old program FILE (it is what comes back after 20 s without a frame), not of the old process.
Running both at once needs a second UI socket client, a second reader of the input devices and a gate on who may flip; that is row F-SPLIT-62 (planned).
A person who chose another resolution or arrangement in Settings, Displays still gets a mode set at a restart: the program opens with the default plan and
applies the person's choice after sign-in, as at boot (run the check with the default display settings first, then once with a chosen resolution and note what happens).
After a live restart of the CORE the kept handle is gone (it is close-on-exec), so the first UI start after it is quiet but opens the card itself; the
kernel has put its own framebuffer back in between (one display change), and the take-over skips the mode set when the mode is the same.

## 3. Compared with the core's live restart

The core swaps itself by an exec of the same process 1: the pid, the children and the request file stay, and the new program must report healthy within
20 s or the old file is run again. The UI program cannot exec in place (its state is not written for that), so the same idea is applied one level down:
what stays across the swap is the card's open file (held by the supervisor), and the 20 s health sign is the first frame.

## 4. Device check (owner or lead; Lenovo lenovo-105 first, then Mac mini 2018, Mac mini 2014, HP Pavilion 16)

Nothing here was run. Do it when the person is not working on the machine. Signed in, on Home, no app open that plays video.

1. Note the build and the display path: `iyakki dev --device NAME info`, then `iyakki dev --device NAME logs --kernel | grep -E 'displays driven by the shell|framebuffer, '`.
   The Lenovo drives its panel through the card (`/dev/dri/card1`); a machine that prints only the `framebuffer` line uses the framebuffer device.
2. Push a UI program built from this branch once (`iyakki dev --device NAME push-apps --bin NEW --target /usr/bin/iyakki-ui --layer live-ui --against EXACT_FILE_ON_DEVICE`).
   This first push is still served by the OLD core and the old program's stop path. For the full path the core must be from this branch too (a stored
   patch and one restart of the device, or a live restart of the core).
3. With core and UI program from this branch: push the UI program **10 times in a row**, about 30 s apart. Watch the screen each time.
4. After each push read the kernel log: `iyakki dev --device NAME logs --kernel --day YYYY-MM-DD | tail -80`.

Expected at every push:

| Check | Pass |
|---|---|
| Screen | The last picture stays, then the new one appears. No black frame, no boot screen, no flicker, no backlight blink. |
| `ui program: launch quiet start, the display is already up (... the kept card handle is handed on)` | present (on a framebuffer-device machine: `no kept card handle`) |
| `display step: the program stops and leaves its last picture on the screen` | present, from the old program (card machines) |
| `display step: eDP-1 taken over as it is (2560x1600, the picture on it stays); no mode set` | present, one per display (card machines) |
| `display step: mode set on ... begins` | ABSENT |
| `splash:` lines, `fb: FBIOPAN_DISPLAY done`, `console: KDSETMODE`, `console: already in graphics mode` | ABSENT after the push |
| `amdgpu ... DMCUB error`, any `*ERROR*` of `drm`, `i915`, `nouveau`, `amdgpu` | ABSENT |
| `ui program: the pushed program put its first frame on the screen after N ms; the one before it is retired` | present, N well under 20000 |
| `display step: N framebuffer(s) of the program before removed after our own frames were shown` | present once per push (card machines) |
| Machine | answers `iyakki dev --device NAME state` after every push; pointer and keys work |

5. Crash path: `iyakki dev --device NAME shell -- pkill -KILL -x iyakki-ui` (or the dev kill command of the build), three times. Expected: the picture
   stays, the same `quiet start` and `taken over as it is` lines, no boot screen, no `DMCUB error`.
6. Way back after 20 s without a frame: this cannot be provoked on a device with an ordinary build (a program that starts but never draws is needed).
   It is covered by the unit test `uiswap::tests::a_pushed_program_without_a_first_frame_in_20_s_is_rolled_back_to_the_one_before` only; say "not run" in the log.
   If it ever happens in the field the line is `ui program: the pushed program showed no frame in 20 s; the one before it is started again`.
7. Memory: after the 10 pushes `iyakki dev --device NAME diag` shows no growth of used memory beyond one program's buffers (the old buffers were removed).
8. If anything fails: create `/etc/iyakki/ui-swap.off` (or boot with `iyakki.uiswap=off`), repeat one push and note whether the old path behaves as
   before. Send `iyakki dev diag` (its section `known issue patterns` counts the `DMCUB error` lines) and the kernel log of the day.

Record the result in a manual run log and in KI-50700, KI-50701 and KI-50702; rows F-SPLIT-60 and F-SPLIT-61 stay `Manual needed` until then.
