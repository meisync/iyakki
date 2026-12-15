# The remote screen's picture path: measured, and what changed (2026-12-07, lane mrender)

Owner, 2026-12-06, looking at his phone connected to the Mac mini in Remote screen mode with Browser open on Wikipedia: "rendering can be optimized by only getting delta pixels or compression? It's like it keeps reloading." His screenshot (`mobile-home-shots/phone-remote-screen-bar-1207.png`) shows the top of the page drawn, one column of the next rows drawn, and the rest of the picture area black.

## 1. How the computer's screen reaches a client today (read from the code, not guessed)

| Question | Answer |
|---|---|
| What travels | **Pixel tiles**, not a display list. The shell (or `iyakki-ui`) draws the person's screen into an RGBA buffer; `iyakki_link::pixelcodec` (shared by the browser tab, the connector and the client session) cuts it into 64 x 64 tiles and sends only tiles that differ from what the client already has (`Streamer`: it remembers per tile the last pixels sent). The client engine (`iyakki-client-engine`, WebAssembly) decodes them onto a persistent framebuffer. |
| Delta / damage | Yes: tile level, by comparing with the remembered picture (no damage rectangles needed from the shell). An unchanged screen produces no message at all. |
| Compression | Per tile: one colour (3 bytes), a palette of up to 256 colours (bit-packed), PNG-style row filters (None, Sub, Up, Paeth) for many colours, and for photo-like tiles at the lower levels a lossy form (colour quantising, or luma plus half-resolution chroma). All tiles of a message are deflated together (raw deflate, `miniz_oxide`; the browser inflates it with `DecompressionStream("deflate-raw")`, the wasm engine with `miniz_oxide`). A lossy tile is sent again exactly after it has been still for 250 to 600 ms. |
| WebSocket compression | None (no permessage-deflate); the codec does its own, and deflating twice would only cost CPU. |
| Colour format | RGB, 3 bytes per pixel before coding; alpha always 255; no colour management. |
| Resolution | The machine's screen size as reported (`size` input sizes it to the page's viewport within the machine's limits), up to 4096 per side; at the lowest level the picture is halved (scale 2) before coding and stretched by the client. |
| Frame rate | Flow control in `iyakki-remote::adapt::Controller`: two unacknowledged messages at most, a minimum gap per level (16, 33, 100, 200 ms), a key or click sends at once; the level is chosen from measured throughput and round trip (quickly down, slowly up); a message carries about a quarter second of the link (16 KiB to 1 MiB, 96 KiB before the first measurement); a stall of 2 s steps down. |
| Draw on the page | `page.js` drew on `requestAnimationFrame` (one draw for many messages) but copied the WHOLE framebuffer with `putImageData` each time. |

## 2. How it was measured

`crates/iyakki-remote/tests/render_measure.rs` (no hardware, repeatable, about one minute in release): the server side is the real one (`PicturePump`: tile streamer, controller, deflate), the client side is the real client decoder (`iyakki_client_engine::picture`, the code the browser runs as wasm), the line is simulated (a rate, a delay each way, one message pipe, a virtual clock with 1 ms steps), and the screen is a synthetic 1920 x 1080 Wikipedia-like page (dark title bar, static link column, text rows drawn as anti-aliased runs, two photo-like blocks, a blinking caret). It is NOT a recording of the Mac mini; the real shell's text and the real site's images will compress differently, so read the numbers as relative (before and after on the same scene) and as the shape of the cost, not as megabytes you will see on the phone. Run it: `IYAKKI_RENDER_MEASURE_OUT=file cargo test --release -p iyakki-remote --test render_measure -- --nocapture` (on a build host: `dist/buildhost/rcargo WORKTREE test --release -p iyakki-remote --test render_measure -- --nocapture`).

Three lines: LAN (10 MB/s, 2 ms), 4G (400 kB/s, 60 ms), a lossy VPN (80 kB/s, 250 ms). "before" is a client that does not offer `picture.copy` (what every client got until now); "picture.copy" is the new stream. Scenes: first picture of a connection, 10 s idle with a caret blinking, a 6 s scroll of 40 px every 100 ms, 5 s idle after it, and a page load of 4 s.

| Scene | Line | Client | Bytes | Msgs | Bytes/s | Largest msg | Never-drawn share at worst | Exact after the action | Size changes | Levels | Different at end |
|---|---|---|---|---|---|---|---|---|---|---|---|
| first picture (connect, page already open) | LAN 10 MB/s, 2 ms | before | 612533 | 5 | 30627 | 275601 | 81.0% | 100 ms | 0 | balanced | 0.0% |
| idle, caret blinking 10 s | LAN 10 MB/s, 2 ms | before | 7690 | 20 | 427 | 402 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| scroll 40 px / 100 ms for 6 s | LAN 10 MB/s, 2 ms | before | 19251239 | 71 | 1375088 | 354145 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| idle after scroll 5 s | LAN 10 MB/s, 2 ms | before | 3760 | 10 | 289 | 393 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| page load (4 s of content appearing) | LAN 10 MB/s, 2 ms | before | 630155 | 15 | 45011 | 187379 | 0.0% | 0 ms | 0 | balanced | 0.0% |
| first picture (connect, page already open) | LAN 10 MB/s, 2 ms | picture.copy | 612533 | 5 | 30627 | 275601 | 81.0% | 100 ms | 0 | balanced | 0.0% |
| idle, caret blinking 10 s | LAN 10 MB/s, 2 ms | picture.copy | 2160 | 20 | 120 | 115 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| scroll 40 px / 100 ms for 6 s | LAN 10 MB/s, 2 ms | picture.copy | 1163821 | 60 | 83130 | 50334 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| idle after scroll 5 s | LAN 10 MB/s, 2 ms | picture.copy | 1080 | 10 | 83 | 115 | 0.0% | 0 ms | 0 | balanced>lossless | 0.0% |
| page load (4 s of content appearing) | LAN 10 MB/s, 2 ms | picture.copy | 612953 | 15 | 43782 | 187379 | 0.0% | 0 ms | 0 | balanced | 0.0% |
| first picture (connect, page already open) | 4G 400 kB/s, 60 ms | before | 533661 | 17 | 26683 | 43515 | 81.0% | 1780 ms | 0 | balanced>low | 0.0% |
| idle, caret blinking 10 s | 4G 400 kB/s, 60 ms | before | 7630 | 20 | 424 | 398 | 0.0% | 0 ms | 0 | balanced>low | 0.0% |
| scroll 40 px / 100 ms for 6 s | 4G 400 kB/s, 60 ms | before | 1061720 | 57 | 75837 | 46977 | 0.0% | not in time | 1 | balanced>low>verylow | halved |
| idle after scroll 5 s | 4G 400 kB/s, 60 ms | before | 393624 | 31 | 30279 | 47912 | 0.0% | not in time | 2 | balanced>low>verylow>low>verylow | halved |
| page load (4 s of content appearing) | 4G 400 kB/s, 60 ms | before | 502048 | 23 | 35861 | 38329 | 0.0% | 0 ms | 0 | balanced>low | 0.0% |
| first picture (connect, page already open) | 4G 400 kB/s, 60 ms | picture.copy | 533661 | 17 | 26683 | 43515 | 81.0% | 1780 ms | 0 | balanced>low | 0.0% |
| idle, caret blinking 10 s | 4G 400 kB/s, 60 ms | picture.copy | 2160 | 20 | 120 | 115 | 0.0% | 0 ms | 0 | balanced>low | 0.0% |
| scroll 40 px / 100 ms for 6 s | 4G 400 kB/s, 60 ms | picture.copy | 734690 | 39 | 52478 | 51800 | 0.0% | not in time | 1 | balanced>low>verylow | halved |
| idle after scroll 5 s | 4G 400 kB/s, 60 ms | picture.copy | 417635 | 25 | 32126 | 46977 | 0.0% | not in time | 2 | balanced>low>verylow>low>verylow | halved |
| page load (4 s of content appearing) | 4G 400 kB/s, 60 ms | picture.copy | 512700 | 20 | 36621 | 49576 | 0.0% | 0 ms | 0 | balanced>low | 0.0% |
| first picture (connect, page already open) | VPN 80 kB/s, 250 ms | before | 214218 | 27 | 10711 | 25284 | 81.0% | not in time | 1 | balanced>verylow | halved |
| idle, caret blinking 10 s | VPN 80 kB/s, 250 ms | before | 11870 | 20 | 659 | 611 | 0.0% | not in time | 0 | balanced>verylow | halved |
| scroll 40 px / 100 ms for 6 s | VPN 80 kB/s, 250 ms | before | 313425 | 49 | 22388 | 13546 | 0.0% | not in time | 0 | balanced>verylow | halved |
| idle after scroll 5 s | VPN 80 kB/s, 250 ms | before | 45692 | 11 | 3515 | 14013 | 0.0% | not in time | 0 | balanced>verylow | halved |
| page load (4 s of content appearing) | VPN 80 kB/s, 250 ms | before | 207470 | 30 | 14819 | 17571 | 0.0% | not in time | 1 | balanced>verylow | halved |
| first picture (connect, page already open) | VPN 80 kB/s, 250 ms | picture.copy | 214218 | 27 | 10711 | 25284 | 81.0% | not in time | 1 | balanced>verylow | halved |
| idle, caret blinking 10 s | VPN 80 kB/s, 250 ms | picture.copy | 2590 | 20 | 144 | 140 | 0.0% | not in time | 0 | balanced>verylow | halved |
| scroll 40 px / 100 ms for 6 s | VPN 80 kB/s, 250 ms | picture.copy | 315835 | 49 | 22560 | 13926 | 0.0% | not in time | 0 | balanced>verylow | halved |
| idle after scroll 5 s | VPN 80 kB/s, 250 ms | picture.copy | 36260 | 12 | 2789 | 14138 | 0.0% | not in time | 0 | balanced>verylow | halved |
| page load (4 s of content appearing) | VPN 80 kB/s, 250 ms | picture.copy | 200868 | 27 | 14348 | 16520 | 0.0% | not in time | 1 | balanced>verylow | halved |

(The "Never-drawn share" of the first picture is 81 percent in every row because the first message of the pump carries 96 KiB, so the rest of the picture follows: this is the "only a part of the picture" the owner saw while a picture arrives. It reaches the whole picture after 100 ms on a LAN, 1.8 s on 4G; on the 80 kB/s line the controller halves the picture.)

## 3. What was found

1. **The black picture (KI-5480).** The client's decoded picture was CLEARED whenever its size changed (`Canvas::ensure` allocated a new zeroed buffer). Its size changes whenever the controller crosses between the halved level (scale 2) and a full-size one, or the machine resizes its screen to the viewport. After the change the machine sends every tile of the new size, but a slow line brings them over several messages, so the person sees black filling in from the top left, row by row: the same picture as in the screenshot (the first rows of the page, one tile column of the next, the rest black). Proven red on the old code by `render_measure::a_change_of_level_does_not_blank_what_the_phone_already_shows`: 96 percent of the picture blank after a level change on a 120 kB/s line; green after the fix (the old picture is stretched to the new size and stays until tiles of the new size replace it).
2. **"It keeps reloading".** Two causes. (a) The level flapped between the halved and the full-size picture (on 4G: balanced, low, verylow, low, verylow within 20 s), and each crossing is a full resend. The climb out of the halved picture now waits 12 s instead of 4 s (`adapt::the_climb_out_of_the_halved_picture_waits_longer_than_the_other_steps`). The flapping itself is not gone: see KI-5482. (b) **Scrolling cost the whole picture.** A scroll of 40 px per step changes every tile, so every step resent the whole page: 19.3 MB in 6 s on the LAN (about 270 KB per message, 71 messages), which no phone link carries, so the controller halves the picture and the person watches blur and reload. No idle problem was found: an unchanged screen sends nothing, a blinking caret was 770 bytes per second.
3. **No resize feedback loop.** The new top bar (lane mtoolbar) changes the layout (`fit()`), not the viewport size the engine sends (`size` is sent only from the window `resize` event, debounced 200 ms), and the `ResizeObserver` on the bar only re-fits. No loop was found, so none was fixed.
4. **The whole framebuffer was copied to the canvas for every message.** Fixed: the engine now says which rectangle each message changed and the page copies only that (below).
5. **The picture is tiny on a phone.** A 16:9 screen fitted to a 360 px wide page is 0.19 of its size. Pinch zoom and two-finger pan existed; they zoomed about the page's centre, not about the fingers.

## 4. What changed

* **Client picture is never blanked** (`iyakki-client-engine::picture::Canvas::ensure`, the same rule in `iyakki_link::pixelcodec::Canvas`): a size change stretches what is there (nearest pixel).
* **Damage rectangle** (`Canvas::take_damage`; the `frame` record of the engine carries `dx dy dw dh`, additive): `page.js` unions the rectangles of the messages that arrived between two animation frames and calls `putImageData(img, 0, 0, x, y, w, h)` for that part only (`unionRect`, `clipRect` in `engine.js`, tested in node). A record without a rectangle (an older engine) draws the whole picture.
* **Scrolled pages as copies** (capability `picture.copy`, additive): tile type 5 means "copy this rectangle of the picture you already hold from (x, y)" (11 bytes), found per tile column by `iyakki_link::scrollcopy` (row hashes, a vote for the shift, byte-for-byte verification, never from a lossy source, applied in the order that keeps overlapping rows whole). The same capability turns on tiles cut to the rows that changed (a strip of new text, a caret). Offered by the wasm engine and by every instance (`cap::PICTURE_COPY`, `cap::SERVER_PICTURE`); agreed only when both offer it, so an old client or an old instance gets the stream it always got. Both decoders (the connector's and the engine's) and the encoder are covered by `iyakki-client-engine/tests/render_keep.rs`.
* **Climb out of the halved picture waits 12 s** (`adapt.rs`).
* **Phone reading** (`page.js`): pinch zooms about the fingers (`zoomAt`), up to 8 times (5.3 is the machine's own pixels on a 360 px page), and the Fit button now cycles Whole picture, Fill height, 100 percent (one machine pixel per page pixel, pan with two fingers), Whole picture.

Not done: a lossy photo option ("Data saver" JPEG/WebP; the codec already has lossy quantising and chroma levels, chosen automatically and by the Data saver button), "zoom to the focused region" (the client does not know the focused region; it needs a field in the picture stream), a controller review for the 4G flapping (KI-5482), and a run against the real Mac mini through a phone (KI-5481).
