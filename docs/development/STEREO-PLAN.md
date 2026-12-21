# Stereo camera app and custom recognition (queued 2026-12-19)

Owner: a stereo camera is connected to the Lenovo ("3D USB Camera", 32e4:0035). It works in the CAMERA tile at 1600x600 MJPEG, about 61 fps: one side-by-side frame, 800x600 per eye, both eyes rotated 90 degrees. There is no STEREO app yet. Goal: use it, test it extensively, then train an IYAKKI model for objects and their distance, road, lanes, signals and signs.

Rows F-STEREO-01 to F-STEREO-06 (not parked).

## Order
1. `iyakki-stereo` crate (F-STEREO-04, with the maths of F-STEREO-03): split and rotate, rectification, matching to disparity, depth. Pure Rust, tests first on generated image pairs with a known shift.
2. STEREO app on the UI SDK (F-STEREO-01/02) over a core camera facet (cameras through the core are merged on dec20; pictures cross the socket as RGBA today, JPEG later).
3. Calibration wizard (F-STEREO-03) with a printed checkerboard; real distances measured with a tape.
4. Recording sessions (F-STEREO-05), then labelling and training (F-STEREO-06).

## Rules
Everything through the core; consent for the camera; no third-party code in the image (matching is our own code; training job runs in an isolated pod, vendor images pulled at the person's request); detector code and datasets permissive or checked one by one (the common YOLO code is AGPL: not used); tests first; touch and sweep stay frozen.
