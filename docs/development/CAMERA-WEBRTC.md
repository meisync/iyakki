# Camera as WebRTC: Browser calls and live stream (design, 2026-12-16)

Owner, 2026-12-16: "Need a settings config on camera to start the selected webcam as webrtc." Chosen meaning: BOTH. **(A)** Settings, Cameras picks the
webcam the Browser's calls and meetings use, so sites like Meet and Zoom see it. **(B)** A per-camera switch that shares the camera as a live WebRTC stream
that another browser, phone or paired computer opens by a link. Rows: F-CAM-60 (settings, core, tools: written), F-CAM-61 (engine path for A: planned),
F-CAM-62 (stream sender for B: planned). Related: F-BROW-69, F-BROW-72, F-BROW-73, F-SDK-8914.

## 1. What is written now (code, Mac host tests only)

Settings, Cameras (`tab:cameras`, aliases `webcam`, `webrtc`; everybody, for their own cameras). Per camera, buttons with the camera's name in their accessible name:

| Control | Setting word | Meaning |
|---|---|---|
| Use NAME for Browser calls / Stop using NAME for Browser calls | `browser_calls` / `browser_none` | One camera at a time (a radio). Any camera the person may watch. |
| Share NAME as live stream / Stop sharing NAME | `share_on` / `share_off` | A switch per camera. Only a camera the person owns or one plugged into this computer (a camera they may only watch has no share button). |
| Always allow NAME / Ask every time for NAME | `always_on` / `always_off` | Whether a start asks the camera card each time (default: asks). |

Two honest lines sit at the top while they are true: **Engine not built here** (the web engine has no camera path: WEB_MEDIA off, F-BROW-72) and **Stream sender not
built yet** (B). With the sender missing, `share_on` is kept but says "nothing streams". Everything is OFF by default and nothing starts by itself: a choice only
says what MAY start.

Core API (additive methods on the `Cameras` facet, `iyakki-core-api::cameras`; one shared rule module `cameras_webrtc`, used by the real core and the fake):
`webrtc_status(user) -> WebrtcStatus` (rows with `browser`, `share`, `always`, `may_share`, `state`; `engine_note`, `sender_note`; `viewers`; `link`; free, reads
nothing from a camera), `webrtc_set(user, camera, setting) -> sentence` (the person's own preference, refuses a camera they may not watch, or share), and
`webrtc_browser_camera(user)` (what the engine hook asks). They travel over the UI socket as `cameras.webrtc_status` (view scope) and `cameras.webrtc_set`
(consent scope). Kept per person in `<data>/cameras/webrtc-<person>.json` (ids only, mode 0600, atomic, a damaged file reads as nothing chosen, a camera that is
gone or no longer theirs is never returned). Audit: `cameras.webrtc` with the setting word and the camera NAME (no address, no token). Chat tools:
`camera_webrtc_status` (free) and `camera_webrtc_set` (asks a card; the page itself has only the free read tool). A paired computer's press on the page is refused
like every card (`card_gate`). Failure texts: "no such camera, or you are not on its list of people who may watch"; "only the owner of a camera, or a camera plugged
into this computer, can be shared as a live stream".

## 2. Path A: the selected webcam reaches the web engine (planned, F-CAM-61)

The engine is WPE WebKit 2.50.5 with GStreamer 1.24 (`webrtcbin`, libnice, libsrtp, DTLS from OpenSSL), not a Chromium engine. Capture devices come from GStreamer
device providers (the in-house `iyakkimic` provider for microphones is the model, F-BROW-77); the mock devices (F-BROW-73) are GStreamer test sources inside the
engine, so there is **no small place to feed the selected camera into the mock path**: nothing was wired.

Design: (1) a provider `iyakkicam` (C, in `dist/webview/wpe-helper`, next to `micshare.c`) lists ONE video device, "IYAKKI camera: NAME", only when the core says a
camera is chosen (`webrtc_browser_camera`). (2) The page process never opens `/dev/video*`: the `v4l2` plugin in `iyakki_web_media.fragment` must be ranked NONE for
pages (it is there for the mock/MJPEG path; it is a rule break if a page can open a device node itself). (3) The source element `iyakkicamsrc` reads frames from a
shared-memory ring that the Browser tile fills: the tile opens a camera view through the core (app name `browser`), so the camera consent card, "always" answers,
the red indicator and the audit are the core's, per app. (4) The existing per-site question (F-BROW-69: Allow SITE to use your camera?) stays; both answers are
needed. (5) The red "Camera on" sign of the shell (F-BROW-69) shows while a page captures; ending the capture closes the core view.
Needs the WPE rebuild with WEB_MEDIA=1 (about 9 h, never run). Nothing else can prove this path.

## 3. Path B: sending the camera as a live stream (planned, F-CAM-62)

Hard part: DTLS-SRTP, ICE, and a video encoder (a UVC webcam gives MJPEG or raw frames; WebRTC needs VP8, VP9 or H.264; the image has VP8 and Opus and no H.264 encoder).

| | Reuse the engine's WebRTC (a tiny local page or `webrtcbin` pipeline publishes the camera, viewers connect WHEP-like) | In-house Rust sender | `webrtc-rs` crates |
|---|---|---|---|
| Effort | small: about 200 lines of page or pipeline plus a signalling endpoint in the core (offer in, answer out) | large: ICE-lite (about 400 lines), DTLS 1.2 with SRTP key export (about 2000), SRTP (about 400), RTP packetizer, and a VP8 encoder (big) | small to wire, large to audit (about 60 crates) |
| Licence | engine already in the image: LGPL/BSD, nothing new | ours (Apache-2.0) | MIT/Apache, but needs the licence check and the "build in-house" decision |
| Size | none new; a hidden engine view costs RAM (about 300 MB) while sharing | about 0.5 MB | several MB |
| Security | media leaves from the engine process; the core gates the frames that go in (card, LAN or paired only) | smallest surface we control | large surface |
| Needs | the same WEB_MEDIA rebuild as A | nothing but still unproven | nothing |

**Decision: reuse the engine's WebRTC for B** (same stack as A, same rebuild, no new dependency, VP8 already there). An in-house sender only makes sense if sharing must work
without the Browser engine; that is a later row, not now. If the owner wants a viewer link before the engine is built, an MJPEG-over-HTTPS viewer is the honest
stop-gap (not WebRTC, and it would be labelled so).

Behaviour when built: per camera `share_on` + a start (consent card on the first start and each time unless "Always allow NAME"); the core makes a link
`https://NAME.local:PORT/cam/TOKEN` and a QR; who may open it: paired devices only (default) or a signed token link with an expiry (default 1 hour, at most 24); the
page shows viewer count and a **Stop sharing** button; the shell shows a red sign "Sharing NAME: N viewers. Click to stop." on every screen while streaming. Streams
are LAN or paired only; the admin may allow more (a setting that does not exist yet). No frame leaves the device before the card is allowed. Audit lines:
`cameras.webrtc.start`, `.viewer`, `.stop` (names and counts only).

## 4. Not done and why
The engine hook, the sender, the link and QR, the viewer count and the on-screen indicator for streaming need the WEB_MEDIA engine, which has never been built or run;
nothing here was run on a device or a camera. New known issues: KI-30800 to KI-30802.


## Owner decision 2026-12-18: the sender (path B) uses str0m with the system encoders

The owner picked this route for the live-stream sender (it replaces the 2026-12-16 "reuse the engine's WebRTC" choice for path B; path A, a page in the full engine, still uses the engine):

- WebRTC protocol in Rust with `str0m` (crates.io 0.26.0, licence `MIT OR Apache-2.0`, sans-IO, so it fits the core's own event loop). Our binary stays Apache-2.0.
- Video encoding is done by the operating system's own libraries, not by code we ship: a GStreamer pipeline or VA-API (the GPU encodes), with the ffmpeg route (installed by the person's click, built on the device from pinned sources as in the AV add-on plan) as the second way. H.264 licence fees stay with the system library or the driver; VP8 (royalty free) is the first codec so a computer without a hardware encoder still works.
- It needs GStreamer or the VA-API driver on the target computer; the Cameras page says so in words when they are missing instead of failing silently.
- Rows: F-CAM-62 (the sender) keeps its consent, audit and red-sign rules; new rows F-CAM-63 (str0m session in the core) and F-CAM-64 (system encoder helper with capability check) carry the work. All planned, nothing written yet.
