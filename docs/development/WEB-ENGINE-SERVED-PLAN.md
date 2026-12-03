# The full web engine served by the core (KI-1095, rows F-SDK-1400 to F-SDK-1419)

Owner decision 2026-11-29: the Browser tile of the UI program gets the FULL web engine, and it gets it through the core. The core starts and
supervises the engine's helper program (`/usr/libexec/iyakki/webview-helper`, protocol in `docs/WEBVIEW-PROTOCOL.md`); the program never
spawns a process. The program only shows frames and sends input and script requests over the UI socket.

## Why (the fault)

`Browser` asks `cx.agent.webengine_offered()` before it starts the engine. In the program the facade answered the quiet default `false`
(`impl AgentOther for RemoteAgentApi {}`), so the tile showed the built-in reader: a canvas was skipped and an inline SVG was drawn by the
reader (KI-1095, check `browser_engine_pages`). Serving six data calls would only have made the program start the helper itself with
`Full::start`, which the core rule forbids (`CORE-ACCESS-MODEL.md`, `UI-BOUNDARY.md`: the program holds no process, device or profile file).

## Shape

One served root, one served object per tab.

* `ServicesHandle::core_webengine` gives the object `CoreWebEngine` (the engine of this machine, as the person signed in on the connection
  sees it). Its calls are the data calls that used to be quiet: `offered`, `platform_note`, `allowed(url)`, `full_by_default(host)`,
  `missing_engine_banner(host, gave_up)`, `user_agent_suffix`, `sessions` (how many tabs this person has open), and `open(spec)`.
* `open(spec)` starts one engine session and returns the id of a `CoreWebSession` object that lives as long as the connection holds it. The
  spec says only what the tab knows: the size of the page area, the UI scale, the zoom, the host it opens (for the graphics switch of that
  site), the site-app id (when the tab is a site app) and a short list of `IYAKKI_WEBVIEW_*` tuning values the person's Speed and memory choice
  produced. It carries no path, no program name and no environment: the core decides the helper, the profile folder, the environment, the
  user-agent suffix and the allowed hosts from the account.
* `CoreWebSession` calls: `send(blob)` (one protocol message of the program to the helper, the binary form `ToHelper::encode`, base64),
  `poll()` (everything since the last call: the helper's events, in order, the new picture part and, once, why the helper is gone),
  `close()`. There is no call that names a file, a socket or a process.

In the program, `RemoteAgentApi` answers `webengine_offered`, `webengine_allowed`, `webengine_full_by_default`,
`webengine_missing_engine_banner`, `webengine_user_agent_suffix` and the host probe's `webengine_session_served`/`webengine_open` from
these calls (it asks the core; only `offered` is remembered for two seconds because the tile asks at every draw). `webengine_embedded_helper`, `webengine_prepare_profile` and
`webengine_helper_env` stay quiet in the program ON PURPOSE: they name a program and a folder, which the program must not know. Every Core or
facade call is either served or named quiet with its reason (the golden test of `served_facets` and the new guard in `served_webengine.rs`).

## The tab's view of an engine: `iyakki_webview::View`

`Full` (the Browser tile's view of the page) used to hold a `WebView`, which starts the helper itself. It now holds a `Box<dyn View>`, the
small surface it used: `send`, `poll`, `pixels`, `frame_size`, `take_dirty`, `size_wanted`, `pid`. `WebView` implements it (the dev thread
and the old non-split build keep working unchanged); `RemoteEngineView` (iyakki-ui-rpc) implements it over the socket. The tile's code does
not know which one it has.

## Frame transport

The helper writes pixels into a shared file the core made (mode 0600, owned by the core). The program does not read that file: it may run as
another user and it must hold no path of the core. The core's `WebView` copies the dirty parts into its own buffer as it does today
(`poll`), and the served `poll()` returns the union of the dirty rectangle as base64 BGRA rows (premultiplied, the shape `Full` already draws),
plus the picture size. A full picture goes after a resize or when the program says it has none. Pictures bigger than a line travel by the
existing download objects of the socket (`big_values`, F-SPLIT-03), so the caller notices nothing; at most one rectangle is in flight per
poll and the core keeps only the union, so a slow program skips frames, never queues them. Measured limits are in the row notes: this path
costs a copy and a base64 pass per frame and is the slow path. The planned fast path (row F-SDK-1411) is a file descriptor passed over the
unix socket (SCM_RIGHTS, a memfd the core fills), which keeps the person-binding because the descriptor is only sent on the connection that
holds the session.

## Input, script results, events

* Input: the program sends the protocol's own messages (mouse, wheel, key, text, focus, resize, zoom, visible, reload, back, forward, stop,
  navigate, script, permission answer, stop capture, leave fullscreen, extension snapshot, clear cache, media policy, site scope, cache limit).
  The core decodes each one itself (`ToHelper::decode`), so a malformed or oversize message is refused in words, and applies the rules:
  `Hello`, `Ack` and `Quit` are the core's own and are refused from the program; `Navigate` goes through `allowed` (the person's policy; the
  same sentence as `webengine_allowed`); `Script` is at most 64 KB and 5 s; `ScreenSource` (a file path) is refused: a program may not name a
  file for the engine; `Extensions` is at most 1 MB. At most 400 messages and 1 MB per poll interval per session (a flood is refused, the
  session stays).
* Script results and every other helper event (title, address, loading, history, cursor, download, clipboard, fullscreen, audio, media
  support, key system, page meta, page access, dev lines, permission requests, capture state, response headers, blocked navigation, crash, log,
  exit) are the helper's `FromHelper` messages passed on in order in `poll()`; the program's `Full` turns them into the same `Note`s as
  before. The helper's own address changes are judged again by the tile as before, and the core judges `Navigate` itself.
* Permission requests (camera, microphone, screen) are NOT answered by the core: they reach the tile, which asks the person; the answer
  comes back as `PermissionAnswer`. No answer means no (the helper denies on silence).

## Per-person profile and sessions

* The profile folder is `<data>/web-profile/<person>` (mode 0700), `<person>` is the account signed in on the connection, made by the core
  (`webengine::prepare_profile`, which also refuses to start beside protected browser data that is not open). A site app uses the profile of
  `profile_user(person, site id)` as before. The program cannot name another person: the person is never an argument of `open`; it is the
  connection's.
* Sessions belong to the person who opened them and to the connection. Every call of a session object checks that the account signed in on
  the connection is the owner (a sign-out and another sign-in on the same connection does not hand the tab over: refused, and the session is
  closed). An object id of another connection does not exist (objects are per connection); on the raw wire another account's call on a
  guessed id is refused in words. A connection that ends closes every session it held (the helper gets `Quit`, then the group is stopped).
* Limits: 8 sessions per person, 16 on the machine, a session count of 0 is answered `unavailable` in words, never as "no engine". The size
  is clamped (the helper's `MAX_DIM`); the profile folder is shared by the sessions of one person (as with several tabs today) and never by two
  persons (test: two accounts' profile folders are different and the second account cannot make the first one's).

## Approvals and audit

Starting an engine for a person is not an approval event (it is the Browser tile doing what the person asked: open or search a page; the
address is judged by the policy first). What needs a person stays with the person: permission requests (camera, microphone, screen) are
answered on the person's screen, a download is decided by the tile's download code, a script is run only by what the person (or the chat
agent through the existing `browser_*` tools with their approvals) asked. Audit lines of the core, names and kinds only, never a page's
content, address, script text or typed text:

* `webengine.open <person> via the UI program: done|refused: <reason>` (with the site-app id only when there is one),
* `webengine.navigate <person>: address allowed|refused: <reason>` (the host is NOT written),
* `webengine.script <person>: <n> bytes` (the length, never the text),
* `webengine.end <person>: closed by the program | the helper ended: <why> | the connection ended`,
* `webengine.refused <person>: <message kind>` for a message the rules above refuse.

## Never fail silently

* No engine installed: `offered` is false and `platform_note` carries the platform sentence; `open` answers the words
  `iyakki_shared::webengine::NOT_INSTALLED`. The tile shows them in its status line, as before.
* The helper cannot start (profile folder, start timeout 25 s, spawn error): `open` answers the sentence; the tile says so and falls back to
  the reader with the reason on screen (not a silent reader).
* The helper dies: `poll()` returns the exit reason once; `Full` already turns it into the Gone note and the tile's "restart" path.
* The core does not answer: `RemoteEngineView` marks the view gone with the call's own error, once, and the program's log gets one line.
* The program that has no served engine (a core without the root) is told in words (`unavailable: the core did not give the web engine`),
  never "no engine".

## Chat tool and reachability

The existing `browser_*` tools of the agent (open, read, script, headers, access) are the core's own and run on the same engine and approvals.
The read-only tool `web_engine_status` (offered, why not, pages open, engine name and version; never page content) is NOT written yet: row
F-SDK-1414 (planned, KI-1633). Opening a page stays with `browser_open` and its approval.

## What the first slice is (2026-11-29)

Written: the facet and sessions (`iyakki-ui-rpc::served_webengine`), the core's engine (`iyakki-agent::webengine_host`), `iyakki_webview::View`,
the tile over a `View` (`Full::with_view`, `Browser::embedded_full`), the program's facade answers. Tested over the real socket with real accounts
(`iyakki-compose` tests `remote_webengine_real`, `remote_webengine_helper`). Not run: the real WPE helper, the program in QEMU
(`browser_engine_pages`), hardware. KI-1095 closes only when `browser_engine_pages` passes.

## The second slice (2026-11-29, rows F-SDK-1410 to F-SDK-1414)

Written, tested over the real socket with a scripted engine (`remote_webengine_real`), not run on a real helper, in QEMU or on hardware:

* F-SDK-1410 content filter: the spec carries `filter_json` (the rule list, a JSON array, at most 16 MiB; a list over one line travels by the
  upload objects). The core checks it (array, not empty), writes it into the person's own profile folder (`webengine::apply_content_filter`: unchanged
  list keeps its id so the engine's compiled copy is reused, a changed one drops the compiled copies) and sets the helper's filter variables itself. The
  program names no variable (`filter_env` is dropped). What happened is a note of the session (`facts`; the tile shows "not applied" ones in its status
  line and audits all as `browser.full.note`); the core audits `webengine.filter <person>: a rule list of N rules (B bytes) was handed over` (counts only).
* F-SDK-1411 fast frame path: the program calls `poll_fast`; the changed part of the picture is a block `web.<secret>.<x>.<y>.<w>.<h>` of the
  connection. The program asks `bulk.get` and the transport hands over a sealed memory file (memfd, SCM_RIGHTS, the existing F-SPLIT-07 mechanism;
  `BulkSource::get_on` carries the connection id). The secret is 128 random bits from the kernel, made per session, bound to the connection, revoked when
  the sign-in of the connection changes or ends, when the session ends and when the connection ends; a wrong, revoked or foreign name is the same
  "no block of that name". When the fast path cannot be used (no unix socket, an older core, a failed block) the program switches to the slow path (base64
  in the calls) for the rest of the page, says so once in words (`Event::Log`, the program's log) and `View::frame_path()` says `slow`.
* F-SDK-1412 safe graphics fall back: the core judges the death itself (`WebEngineHost::died_at_start` over the log it saw); only after a page of the
  person died at its start on the card, once, within two minutes, the person may call `fall_back_to_software`; the core remembers the card
  (`webgraphics::fall_back_now`), answers in words (status, toast, audit) and audits `webengine.graphics`. The tile restarts the page as before.
  The program's `webgraphics_died_at_start` asks the core (the same rule).
* F-SDK-1413 purpose: the spec says `Browser`, `Media` or `Agent`. A media page reaches `127.0.0.1` only and the core judges every address of it
  (http, 127.0.0.1); an agent page has the hosts of the account. `Full::start_served` serves the MEDIA tile's video page (`VideoRoute::Served`) and the
  chat assistant's browser tab when the process starts no helper itself.
* F-SDK-1414 chat tool `web_engine_status` (read only, Safe, offered with the BROWSER app): offered or why not, the asking person's open pages, the
  engine name and version the helper said last. Served as `CoreWebEngine::status`; the core's own counts for the connection's person.

### Not done, with the reasons

* The sound doctor of a served page still has no helper process id in the program (`pid()` is `None` on purpose: the core runs the helper); a served
  sound doctor call is not written (row F-SDK-1800).
* The desktop dev machine's host session (window mode) is not served (row F-SDK-1801).
* Not run: the real WPE helper, the iyakki-ui program in QEMU (`browser_engine_pages`, `browser_engine_filter`), real hardware. KI-1095 stays open.
