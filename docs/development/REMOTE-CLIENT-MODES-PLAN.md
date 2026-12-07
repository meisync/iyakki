# Remote client modes: proxy, pixel stream, local browser

Status: plan, 2026-11-29. Mode 2 (section 4) is written, see section 4.1; the picker, mode 1 and the mode 3 tie-up are written as first slices, see section 13 (all of it experimental and off by default, proven with fakes and loopback sockets only: no QEMU, browser or machine run yet). Owner decision 2026-11-29 (recorded in [ALPHA-8-DECISIONS.md](ALPHA-8-DECISIONS.md) as D-REMOTE-MODES): the **remote client of the image**, a person using IYAKKI from another computer's browser, gets three selectable **modes**. The full web engine inside the core is a separate lane and is not planned here. Related: [CLIENT-SPLIT-DESIGN.md](CLIENT-SPLIT-DESIGN.md) (the session endpoint, the engine, the one-time link), [CONNECTOR-APP-PLAN.md](CONNECTOR-APP-PLAN.md) (`iyakki-connect`), [WEB-UI-PLAN.md](WEB-UI-PLAN.md) (the `/ui/` page), [CORE-CONTRACT.md](CORE-CONTRACT.md), [UI-RPC-DESIGN.md](UI-RPC-DESIGN.md).

## 1. Where things stand

* `iyakki-remote` (about 6,700 lines) serves the pixel stream: `/` is the desktop picture in a browser tab, `/client/ws` plus `/connect` is the experimental client endpoint (F-CORE-14, F-CLIENT-01..09), `/ui/` is the web UI on `/api/v1/` (served by `iyakki-agent`, F-WEB-16 onward). Sign-in is the account of the machine; the browser gate, rate limits, TLS (`tls.rs`) and the device keys exist.
* The picture comes from one in-process `Shell` per signed-in person (`ShellScreen`, `screen.rs`). The server never touches a `Shell` directly: it talks to the **`Screen` trait** (`input`, `viewing`, `step`, `take_pixels`, `take_copy`, `take_cursor`...) and the **`Gate` trait** (sign-in), and `PicturePump` (`picturepump.rs`) drives them. That seam is what this plan uses.
* `iyakki-remote` names `iyakki_shell::` in 10 files (F-SDK-1361): `screen.rs` (the whole `Shell`, `Gfx`, clipboard, shift state, camera feed, sound owner), `input.rs` (`ui::{Event, Key, Nav}`, `panes::chord_from_name`), `server.rs` (one `Event`), `api.rs`, `devname.rs`, `webswitch.rs`, `devserver.rs` (`ShellEnv`, now partly below the shell as `iyakki-shellenv`, F-SDK-1360), `devconfig.rs` (hostname and UI size helpers), `adopt_server.rs`, `devserver.rs`, `api.rs` (`accounts::UserStore`, `UsersRef`). The default image already runs the shell as the supervised program `iyakki-ui`, so the core links a shell it does not run for the screen and builds another one per browser tab.
* `iyakki-web` is the page model (no JavaScript): URLs, a forgiving parser, blocks of styled spans, a loader under a host policy. `iyakki-webview` is the shell side of the full engine (helper program, frames in a shared file). `iyakki-proxy` is the egress proxy, not a page proxy.

## 2. The three modes in one table

| | 1. Proxy (frame) | 2. Pixel stream | 3. Local browser |
|---|---|---|---|
| What the person sees | IYAKKI's web UI and reader pages drawn by their browser from a page model the core sends, shown in one frame | the picture of the IYAKKI screen on a canvas | the person's own browser runs IYAKKI's web UI or engine against the instance, opened and tied to it by `iyakki-connect` |
| Who renders | the person's browser (HTML from page models) | the instance (`iyakki-ui` draws, the core encodes) | the person's browser; the core serves data |
| Bandwidth | lowest | highest (pictures) | low (later), picture mode at first |
| Works for every app | only apps with a page model or web tile (grows) | every app, today | only apps with a web or WASM tile (grows); picture mode for the rest |
| Needs on the person's computer | any browser | any browser | `iyakki-connect` (2 to 4 MB, an estimate) and an installed browser |
| Today | not built (pieces: `iyakki-web`, `/ui/`) | built, experimental (`iyakki-remote`) | built in part (`iyakki-connect serve` and `window`, F-CLIENT-02) |

All three share the same rules: the core is the only policy point, every call goes through the broker (`CallerKind::Client`), the person signs in with their own password, a device or token alone never opens a vault, and the whole remote client stays **off by default and labelled experimental** until the owner says otherwise.

## 3. Mode 1: proxy (page-model frame)

**What it is.** The core fetches and renders on the person's behalf and hands the browser a page it can draw safely. The person opens `https://machine/frame/` and sees IYAKKI's views as HTML inside one frame, and web pages as a sanitised page model, never as the original site's script. Think of `iyakki-web` served through a proxy into a frame.

**What runs where.** On the instance: the `iyakki-web` loader (host policy, redirects, size limits), a page-model-to-HTML writer (one small function: plain HTML plus a fixed style sheet, no script from the model), and the existing `/api/v1/` for app data. In the person's browser: one static page (our own JavaScript, a few KB) that holds the frame, the address bar and the approval cards. The frame content is a document the core produced; the browser never contacts the target site.

**Facet the core serves.** A new `RemoteFrame` facet in `iyakki-core-api`, so a chat tool, the UI program and the HTTP route use one set of calls: `open(url_or_view) -> frame_id`, `page(frame_id) -> PageModel` (the `iyakki_web` blocks, which already derive serde for the core socket), `act(frame_id, link_or_form)`, `close(frame_id)`, `status()`. The route `/frame/...` is a thin adapter over it, as `/client/ws` is over the broker.

**Security.**
* Auth: sign-in as for `/` (cookie session, CSRF token on every POST, `Host` and `Origin` checks).
* Per person: one frame table per account, unguessable ids, a frame belongs to the session that opened it.
* Sandbox: `<iframe sandbox>` without `allow-scripts` for proxied pages, a strict `Content-Security-Policy` (`default-src 'none'`, images from our own origin only, no inline script), images fetched and re-served by the core (resized, type-checked, byte-limited), links rewritten to `/frame/go?token=` so the browser never leaves the instance.
* Tokens: every link and form carries a one-use token bound to the frame.
* Approvals: host policy of `iyakki-web` and the egress proxy decide what may be fetched; a private or local address is refused unless an approval card says yes; a login form, a download, a camera or microphone request each ask (the last two are never granted in this mode).
* Audit: `remote.frame.open`, `.act`, `.close` with person, session, host, bytes.
* Limits: 8 frames per person, 2 MB per page model, a fetch rate, close after 10 minutes idle, one fetch in flight per frame.
* TLS: the instance's own certificate (`tls.rs`); the target is fetched with the core's trust store.

**What the image must carry.** Nothing new: `iyakki-web` and the static page are Rust and embedded. No web engine, so it fits the lean image.

**Crates that change.** `iyakki-core-api` (the facet and `core-surface.txt`), `iyakki-core-local` or `iyakki-agent` (the implementation), `iyakki-web` (the HTML writer if not there), `iyakki-remote` (route `/frame/`, page, CSP), `iyakki-core-fake` (a fake). No `iyakki_shell::` is named: this mode needs no shell, which makes it the cheapest way for the browser client to be shell-free.

**Does not do.** JavaScript sites, video, web apps. A page that needs script says so in words and offers the pixel stream (the next step of the fallback order).

## 4. Mode 2: pixel stream (drawn by `iyakki-ui`, no in-process `Shell`)

**What it is.** The existing server with one change: where the picture comes from.

**The F-SDK-1361 answer, exactly.** Today `ShellScreen` builds a `Shell` inside the core per tab. In the new design the core links no shell. A person's session is drawn by the program `iyakki-ui`, which the core already supervises, and reaches `iyakki-remote` over the UI socket:

1. The core asks the program, over the UI socket, for `session.open(account, w, h)`. `iyakki-ui` creates a further shell instance for that person that draws into a memory buffer (no `/dev/fb0`), the way `--in-process` already runs the shell without a framebuffer for the tests and the QEMU window. One buffer per web session, sized to the browser window.
2. Pictures travel as the webview helper's do: a shared memory file per session (`/run/iyakki/web/<session>.fb`, mode 0600, owned by the core's user) plus a small framed message on the UI socket (`frame_ready{session, seq, damage rects}`). The wire format of `iyakki-webview::proto` is reused, not invented.
3. Input goes the other way as `session.input` messages (key, text, mouse, wheel, touch, shift, size, clipboard paste). The mapping from browser key names to `Event`, `Key`, `Nav` and chords (`input.rs`, `panes::chord_from_name`) **moves to `iyakki-ui`**: the core sends the browser's raw key record and the program maps it. That removes `iyakki_shell::ui` and `panes` from the core.
4. A new `UiScreen` in `iyakki-remote` implements the existing `Screen` trait over that channel (`step`, `take_pixels`, `take_copy`, `take_cursor`, `take_speech`, `take_clip_request` become messages or fields of the frame record). `UiGate` implements `Gate` by asking the core's own account service (`UserStore` and `UsersRef` live below the shell with F-SDK-1360). `PicturePump`, the codec, the controller, TLS and the WebSocket code stay as they are.
5. What used the in-process shell becomes a message or a core facet: clipboard (today statics in `iyakki_shell::ui::clipboard`) becomes `session.clipboard`; the person's sound owner (`soundowner`) is read from the core; the camera feed (`apps::cameras::client...`) goes through the core handle and the broker; shift state is part of `session.input`.
6. `devconfig.rs` (hostname and UI size helpers) moves to the crate that owns them (`iyakki-shellenv` or a settings crate); `adopt_server.rs`, `devserver.rs` and `api.rs` change `iyakki_shell::accounts` to the accounts crate. These are mechanical once F-SDK-1360 is finished.
7. The in-process `ShellScreen` stays behind a cargo feature `inprocess-shell` (off in the image, on for the tests and the QEMU harness) until the UI-socket path passes the same tests, so nothing regresses (the rule of CLIENT-SPLIT-DESIGN step 8). When the feature is gone, `iyakki-remote` has no `iyakki-shell` dependency and F-SDK-1361 closes.

**Security.** As today (cookie sessions, CSRF, `Host` and `Origin` checks, rate limits, TLS) plus:
* the shared file is per session and per person and unreadable by other accounts;
* the UI program checks on every `session.open` that the account was authenticated by the core (a token minted by the core for that session, not a name the core sends), so a compromised web listener cannot open a screen for someone who did not sign in;
* the number of web sessions is capped (2 per person, 8 per machine);
* only the picture leaves the machine, so a vault stays locked for a session that never typed the password;
* the hard asks (microphone, camera, clipboard from the client) and their approvals and audit lines are unchanged; `session.open` and `session.close` are audited.

**What the image must carry.** `iyakki-ui` already ships; it grows a headless draw target. Nothing else.

**Crates that change.** `iyakki-remote` (`UiScreen`, `UiGate`, input mapping removed), `iyakki-ui-rpc` (a `WebSessions` object, hand-written like `served_devmode`), `iyakki-ui-bin` and the shell (headless session, key mapping), `iyakki-core` (`web.rs` passes a handle instead of `ShellEnv` and stops linking the shell for the web server), `iyakki-shellenv` and the accounts crate (F-SDK-1360), `iyakki-webview` (`proto` reuse, or the frame message moved to a small shared crate).

### 4.1 What is built (lane S9, 2026-11-29)

Mode 2 is written end to end; it is proven with fakes and with a real shell over a real loopback socket, **not** on the default image in QEMU or on a machine (F-SDK-1425).

* **`iyakki-websession`** (new, no shell, no apps, no agent): `wire` (the commands the core queues, the reports the program sends, `RawInput`, the frame-ready message in the format of `iyakki-webview::proto`), `frame` (the per-session shared file, `<dir>/<session>.fb`, mode 0600, `O_NOFOLLOW`, a begin and an end sequence number so a torn picture is never read, `changed_rect`) and `broker` (the core's table: core-minted random session id and single-use token, 2 windows per person and 8 per machine with a refusal that says which, person-bound sessions, the program must be polling or every session ends loudly, audit lines for open, close, refusal, lost and expired; a password, a token and typed text are never in an audit line or a `Debug` line).
* **`iyakki-ui-rpc`**: the hand-written root object `WebSessions` (`poll`, `redeem`, `report`, `frame_dir`) and the program's end `RemoteWebSessions`. **Deviation from the text above:** "the core calls `session.open`" is a mailbox. The UI socket is the program's to call (the core never calls into it), so the core queues the command with the token and the program takes it with a short `poll` (25 ms while a tab is open, 200 ms otherwise); every poll is also "the program is here". The program then asks the core to `redeem` the token (single use, for exactly that session and account) before it draws anything.
* **`iyakki-remote`**: `UiScreen` implements `Screen` and `UiGate` implements `Gate` over the broker (`uiscreen.rs`); the browser's keys and mouse go on as the browser named them (`Input::Raw(RawInput)`); sizes and ranges are still checked by the core. The in-process `ShellScreen`/`ShellGate` moved to `shellscreen.rs`, compiled only with the cargo feature `inprocess-shell`; `screen::default_gate` gives the image the `UiGate` and a dev build an `AutoGate` (the program while it runs, else a shell inside the core). `cargo tree -p iyakki-remote` holds no `iyakki-shell`; the core's `device` feature set does not enable `web-inprocess`; the ratchet is in `crates/iyakki-core/tests/ui_split_dependencies.rs`.
* **`iyakki-shell`**: `webinput::to_event` is the key mapping that used to be the core's `input.rs` (same cases, same tests). **`iyakki-ui-bin`**: `websessions.rs` is the program's worker (one shell per tab on a thread of its own, a memory buffer instead of `/dev/fb0`, a connection of its own per tab so the core's "who signed in on this connection" is the tab's person, `session_environment`).
* **Carried as messages:** clipboard text both ways, the context menu's clipboard request, copied images and HTML, the pointer shape, the page's speech, the display-list mode (`app_open`, `app_input`, `app_close`) and the file transfer (list, read, save).
* **Also carried since 2026-12-06 (F-FLEET-32, not a browser session):** the broker queues `Op::Mirror` (single-use token, the account `@display` that no person can have, one at a time, not counted as a window) and `Op::MirrorRate`; the program then mirrors what it draws on the machine's OWN display into that session's picture file while the core renews the rate (`iyakki-shell::screentap`), with the rectangles of protected fields written after the pixels (`frame::Note`). The fleet's display host reads it (`iyakki-remote::fleet_screen::HostScreen`); see MULTI-MACHINE-SWITCH-PLAN.md section 7.
* **Not carried yet, named, never silent** (rows F-SDK-1441 to F-SDK-1443, known issues KI-1640 to KI-1642): the page's microphone, camera and sound and its rich clipboard items are refused by the session's media policy with the page's usual denial message; the machine's cameras are not offered to a client; the apps' own facets inside the program still ask over the program's first connection (the connection binding of another account's tab reaches the services handle, not those facets).

## 5. Mode 3: local browser (`iyakki-connect` and the installed browser)

**What it is.** The decision of 2026-11-03: no bundled engine and no GUI toolkit; a small `iyakki-connect` program on the person's computer opens their own installed browser against the instance. It exists in part: `serve` (a loopback page) and `window LINK|ADDRESS|NAME` (pins the instance certificate, starts a loopback server that relays the instance's `/connect` page and `/client/ws`, opens Chrome, Chromium or Edge with `--app=` and a private profile).

**What runs where.** On the person's computer: `iyakki-connect` and the browser. On the instance: the session endpoint (`/client/ws`), the `/connect` page and engine (WASM), the broker. The browser runs the engine, which today draws the pixel stream (picture mode) and later display lists and web tiles (CLIENT-SPLIT-DESIGN section 4). So **mode 3 begins as a better-tied way of opening mode 2 and grows into its own drawing**. The differences from mode 2 are the device key, the pin, the saved instance name, the file exchange (`--share`), and later the display-list picture, where the person's browser draws instead of decoding pixels.

**Facet the core serves.** The client session facet that exists (`iyakki-core-api::client`: hello, calls, events, picture stream tagged 1, input, media), plus `ClientModes` for the picker (section 7). Nothing else for the first slice.

**Security.** The strongest of the three: a one-time link in the URL fragment (single use, ten minutes, stored hashed), an Ed25519 device key with the `IYAKKI-SIG` challenge, certificate pinning (the link carries the pin), then the person's password; the device key never opens a vault; revoking in Settings closes the session within a second; capabilities per device (F-CLIENT-08) with hard asks; calls logged with device name and person; rate limits on tokens, signatures and passwords; TLS pinned.

**What the image must carry.** The page and the WASM engine (embedded, already in `iyakki-remote`). The `iyakki-connect` binary is **not** in the image: the person downloads it from the instance's own page (`/connect/download`, served only if an administrator put a file there, signed with the downloads-manifest key) or from the project's release page. This keeps the rule that third-party and optional tools are never shipped unasked.

**Crates that change.** Little at first: `iyakki-remote` (the download route, the mode in the link), `iyakki-connect` (the mode in the saved instance, a `--mode` argument), `iyakki-client-engine` (display-list mode later), `iyakki-core-api` (`ClientModes`). Mode 3 in picture mode reads the same `Screen`, so it gains the shell-free picture source of section 4 with no extra work.

## 6. What the core serves, in one place

| Mode | Route | Facet | Existing code |
|---|---|---|---|
| 1 | `/frame/` | `RemoteFrame` (new) | `iyakki-web`, `/api/v1/` |
| 2 | `/` and its WebSocket | `WebSessions` over the UI socket (new, core to UI program) | `iyakki-remote` server, codec |
| 3 | `/connect`, `/client/ws` | client session (exists) | `clientsession.rs`, `clientpage.rs` |
| all | `/modes` (JSON for the picker) | `ClientModes` (new) | none |

All routes answer a plain 404 while the whole remote client is off, as `/client/ws` does today.

## 7. How the person picks the mode

* **Settings, Remote access** (the page that has "Serve this desktop to browsers" and "Connect a client (EXPERIMENTAL)"): a row "Remote client mode" with three buttons (Frame, Screen picture, My browser), each with one line of what it costs and cannot do, and a line saying which are ready on this image ("Frame: not built in this image" is a true answer). The row sets the **default for this machine** (administrator) and a **per-person choice** (any person, for their own sign-ins). The browser sign-in page also offers the choice, remembered in the person's browser, so a person on a slow line can pick Frame before signing in; the machine default is only a default.
* **Chat tools** `remote_mode_status` (free: the modes, which are ready, the default, the person's choice, the last fallback and its reason) and `remote_mode_set` (asks: the machine default needs an administrator and a hard approval card; a person's own choice is a normal ask; both audited as `remote.mode.set` with old and new value). They live in `iyakki-agent` beside the existing web access switch.
* The facet `ClientModes` (`status`, `set_default`, `set_person`) is what the page, the tools and `/modes` all call.

## 8. Fallback order and never-silent failure

When the person's choice cannot be served the order is: **requested mode, then pixel stream, then frame**. The pixel stream works for every app and runs no script but ours; the frame is last because it covers the least. A person who asked for mode 3 and has no `iyakki-connect` gets the pixel stream in their browser and is **told at the top of the page** ("Your own browser mode needs the IYAKKI connect program; showing the screen picture instead. Download it here.").

Rules (owner 2026-11-26, never fail silently):
* every fallback is a visible banner with the reason in words and a button to the missing piece;
* every refusal (mode off, not built, too many sessions, UI program not running) carries a stable error code from the client protocol's list, one new code per cause, each with its message;
* the access log gets `remote.mode.fallback` with requested, served and reason;
* a mode that fails after it started (the UI program restarts, the UI socket drops) shows "Reconnecting" and resumes from the sequence number, then gives up after the back-off with a message and a Retry button, never a blank canvas;
* a mode that is not ready is shown in Settings as not ready with its reason, not hidden;
* if every mode fails, the page says so and names the machine-side cause (for example the supervisor's report).

## 9. What to build first

Recommended order; each slice ships and is tested alone:

1. **Pixel stream off the in-process shell** (mode 2, F-SDK-1361; the largest gain, it removes the core's shell link). Smallest first slice: `UiScreen` and `UiGate` against a **fake** UI-socket peer in `iyakki-remote` tests, behind the feature `inprocess-shell`, then one real session (sign in, one frame, one key) in the QEMU harness. Done when `cargo tree -p iyakki-remote` without `inprocess-shell` shows no `iyakki-shell`.
2. **The mode facet and picker** (`ClientModes`, Settings row, chat tools, `/modes`, fallback banner). Smallest first slice: the facet over a fake, status listing the one ready mode (pixel stream) and the other two as "not built", plus the chat tools. It is cheap and gives every later mode one place to appear.
3. **Mode 3 tie-up**: `/connect/download`, the `--mode` argument, the fallback from mode 3 to mode 2 with the banner. Smallest first slice: the banner and the fallback when the connect program is not used (the page is already served).
4. **Mode 1 frame**: `RemoteFrame` and `/frame/`. Smallest first slice: one `http` or `https` URL through `iyakki-web` into a sanitised page in a sandboxed frame with link rewriting and the CSP, one chat tool call and one audit line; forms, images and login pages follow.
5. **Mode 3 display list** (later; needs the drawing crate of the split).

Why this order: step 1 is what the split is blocked on; step 2 gives the others a home; mode 3 is the cheapest to finish because most of it exists; mode 1 is the only new product and benefits most from the owner's answers in section 11.

## 10. Test plan

**Unit** (fakes, no machine):
* `UiScreen` against a fake UI-socket peer: frame ready, damage rects, input mapping, clipboard, cursor, resize, peer gone, peer slow.
* `UiGate` refuses a name the core did not authenticate.
* The key mapping tests move with the code to `iyakki-ui-bin` (the cases of `input.rs` today).
* `ClientModes` ordering and fallback table: all combinations of ready and not ready, one assertion each for the banner text and the audit line.
* `RemoteFrame` against a fake loader: redirect, size cap, script stripped, link rewrite, private address refused, per-person table, idle close.
* CSP and header tests on `/frame/` and `/connect`; the `/modes` JSON; session and frame caps.
* A ratchet test that scans `iyakki-remote/src` for `iyakki_shell::` once the feature is off and fails if one appears.

**Integration** (`iyakki-remote/tests`, local plain sockets, as `core_contract.rs` and `shell.rs` do): sign in, one picture, a key, a revoke, in each mode against the fakes.

**QEMU** (the harness; not run by this lane): boot the default image (UI program), open `/` from the host through port forward, sign in, check a real frame with a known colour and that a typed key reaches the program; kill `iyakki-ui` and check "Reconnecting" and the picture back; boot with `iyakki.ui=thread` and check the fallback banner while the in-process feature is on; a real `iyakki-connect window` run for mode 3; the frame mode loading a test page served by the host. **Real hardware** (one pass, later): the Mac mini and one other machine for modes 2 and 3; sound, camera and clipboard stay on the media rows.

Rows move to Test 70 only after a QEMU run of that mode; fakes alone cap at 50.

## 11. Open questions for the owner (five)

1. **May mode 2 ship without the in-process fallback?** Recommendation: keep the `inprocess-shell` feature for one alpha and remove it when the QEMU run and one Mac mini run are green, so a regression cannot cut a person off from their machine.
2. **Machine default or per-person choice?** Recommendation: both; the administrator sets the default and the person overrides it for their own sign-ins, because a person on a slow line should not need an administrator.
3. **May mode 1 (frame) fetch private-network and local addresses?** Recommendation: no by default, an approval card per host for an administrator; it is an easy way to reach the machine's own services from outside.
4. **Where does the `iyakki-connect` download come from?** Recommendation: the instance serves it only if the administrator put the signed file there; otherwise the page links to the release page. The image never ships it.
5. **Do the three modes leave "experimental, off by default"?** Recommendation: the whole remote client stays experimental until the QEMU and hardware runs of modes 2 and 3 pass; mode 1 stays labelled experimental until it has a script-free story for login pages.

## 12. Rows

F-SDK-1361 (the core's shell link for the browser client) is the work of section 4 and stays planned as the umbrella. New planned rows: F-SDK-1420 (the pixel-stream mode drawn by `iyakki-ui`: `UiScreen` and `UiGate`), F-SDK-1421 (the UI program's headless web session and the `WebSessions` object), F-SDK-1422 (mode 1, `RemoteFrame` and `/frame/`), F-SDK-1423 (mode 3 tie-up: download, mode argument, fallback), F-SDK-1424 (the mode picker: `ClientModes`, Settings row, chat tools, banner, audit), F-SDK-1425 (the ratchet and the QEMU run of every mode).

## 13. What is built of the picker, mode 1 and the mode 3 tie-up (lane R, 2026-11-29)

All of it is **experimental and off by default**: it is reachable only while "Serve this desktop to browsers" is on, and the screens, the chat tools and the notes say so. It is proven with fakes and real loopback sockets, **not** on the default image in QEMU, in a real browser or on a machine (F-SDK-1425, KI-1814).

**The picker (F-SDK-1424).**
* `iyakki_shared::remotemodes`: `Mode` (frame, pixel, browser), `ModeBook` (the machine default, which starts as the screen picture, and one choice per person, in `<data>/remote-modes.json`, re-read at every call so every book on the folder agrees), the fallback order (the mode asked for, then the screen picture, then the frame), `Banner` with the words and a button to the missing piece, `Code` (one stable word per cause: `mode_not_built`, `mode_remote_off`, `mode_ui_program_down`, `mode_too_many_sessions`, `mode_connect_missing`, `mode_connect_failed`, `mode_none_ready`), and the audit lines `remote.mode.set` (old and new) and `remote.mode.fallback` (names only).
* **Deviation:** the codes are their own words, not new members of the client protocol's `ErrorCode` (the 21 messages of the client engine are untouched). The facet is not a method of the `Core` trait: it is a hand-written root object `ClientModes` (`iyakki-ui-rpc::served_clientmodes`), served by the core from its book, so `served_facets` is untouched. Every call names the account and the core holds it to the account it bound to the connection; a program that names another account, or a connection nobody signed in on, is refused.
* Readiness is the core's (`iyakki_remote::modes::CoreModeEnv`): the front end is listening, the program `iyakki-ui` is polling, fewer than two windows of the person and eight of the machine, the frame is built in, client connections are on. A mode that is not ready is shown with its code and reason, never hidden.
* Where a person meets it: the sign-in page (a choice remembered in the person's browser, sent with the sign-in; the answer carries the mode served, the banner and, for the frame, the address to go to), `GET /modes` (public: the three modes and why; with a session: also the person's own choice and the last fallback) and `POST /modes` (cookie, CSRF value, own choice only), Settings, Remote access (the SDK page over its real port, and the old page, with the keys `v` for the person's own choice and `V` for the machine default) and the chat tools `remote_mode_status` (free) and `remote_mode_set` (asks; scope `machine` needs an administrator and is a hard card no session grant covers: `toolpolicy::hard_ask`).
* Not done: a Settings page for a person who is not an administrator (F-SDK-1750).

**Mode 1, the frame (F-SDK-1422).** The crate `iyakki-remoteframe`: `RemoteFrame` (`open`, `page`, `act`, `close`, `status`, `reopen`) over `iyakki-web`'s loader; the page model is written as plain HTML with no script and no inline style; the routes `/frame/`, `/frame/view`, `/frame/go`, `/frame/img`, `/frame/open`, `/frame/close`, `/frame/status`; the document's policy is `default-src 'none'; img-src 'self'; style-src 'self'; ... sandbox`, the outer page's `script-src 'self'`; a link works once; a picture is fetched and type-checked by the core; a private or local address (a literal in any spelling, a local name, a name that resolves to one, at every redirect) is refused with `frame_private_host` and an audit line unless an administrator allowed that host with the chat tool `remote_frame_allow_host` (hard card). **Deviation:** the facet is a struct of the new crate (the browser route and the chat tool both live in the core), not a trait of `iyakki-core-api`, and it is not served over the UI socket. Not done: forms and login pages (F-SDK-1751), resized pictures and a connection pinned to the checked address (F-SDK-1752), a frame sign-in that opens no idle screen session (F-SDK-1753).

**Mode 3, the tie-up (F-SDK-1423).** `GET /connect/download` serves the connect program only when an administrator put `<data>/connect-download/iyakki-connect` with its detached signature `iyakki-connect.sig` there and the downloads-manifest key verifies it; else a page that links to the release page and says which case it is. `iyakki-connect window ... --mode browser|pixel|frame` (kept per instance in `instance-modes.json`): the own-browser mode probes the instance's `/connect` page over the pinned connection first and, when it is not served, says so on the screen with the reason and opens the instance's screen picture instead. Not done: a mode that fails after it started, and the instance side of `/client/ws` reading the book (F-SDK-1754).

