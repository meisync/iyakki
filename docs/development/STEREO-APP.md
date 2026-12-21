# STEREO app: distance of things, marks and a road map

Rows F-CAM-26 to F-CAM-31 and the SDK rows next to them in FEATURES.md. Written 2026-12-10 on branch alpha.17/stereo-app.

## What exists

- `crates/iyakki-depth` (pure Rust, no dependencies): block matching with a sum of absolute differences, a two-pass search, a V-shaped sub-pixel fit, a uniqueness ratio and a left-right check; distance = focal_px x baseline / disparity; `Calibration` as an explicit value set (default 70 degrees field of view, 60 mm baseline, `calibrated` false and the note "estimate until calibrated"); box marking (median distance, valid percentage), automatic blobs of equal distance, road line finding on the left picture, a ground plane fit and the top-down map. Synthetic scenes (`synth`) make every test; no real camera was used.
- `iyakki_core_api::stereo`: the `Stereo` facet, one implementation `StereoCore` over a `PairSource`. The fake core and the agent differ only in the source. The agent reads only pictures of a camera view the person already opened and allowed (the camera card is the consent). The detector hook (`ObjectDetector`) has a quiet default and a fake; the real detector is a k3s job and is parked (F-CAM-29).
- Chat: `stereo_distance`, `stereo_lines`, `stereo_map` (free), `stereo_mark`, `stereo_calibrate` (ask). Skill `iyakki-stereo`.
- SDK: `StereoPort`, `MemStereo`, `StereoView`; shell adapter `CoreStereoPort`; app `iyakki-app-stereo` with goldens at three sizes.

## Accuracy, in plain terms

The error of a distance is about z squared divided by (focal length in pixels x baseline) for half a pixel of disparity. With a 640 pixel wide picture, 70 degrees and 60 mm, that is a few centimetres at 2 m and about half a metre at 10 m. Without calibration the focal length and the eye spacing are guesses, so everything can be off by 10 percent or more; the number is always shown as an estimate.

## Road lines and the map

Lines are found on the left picture from brightness and colour cues; for a flat road seen by a level camera a line follows u = p + q t + r / t (t the rows below the horizon), fitted by RANSAC with a tolerance that grows with t and a flank contrast test that refuses bright random texture. A dashed line is one line with a coverage below 1. The ground plane is a RANSAC fit of the depth points; lines are put on the ground by a ray and plane crossing. The map is x to the right and z ahead, in metres; the lane offset is positive when the camera is right of the centre. The map is a plain list. Nothing here steers or moves anything.

## What is not done (parked, never deprecated)

Real camera checks (calibration steps, accuracy, 60 fps on a Pi 5, CPU cost), the two-device hub path, the real object detector job, the wire door for the facet, a launcher tile and a SAMPLE pane. See KNOWN-ISSUES [UNPROVEN] entries from 6560 and the rows.
