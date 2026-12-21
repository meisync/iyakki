# iyakki-stereo

The pure maths of the STEREO app (F-STEREO-03/04), std only, no unsafe: split and rotate the side-by-side frame, rectify with a calibration, find a printed checkerboard and calibrate both lenses and the pair, block and semi-global matching to a disparity map, depth and a ruler. Plain pixel buffers, deterministic, no threads. Plan: docs/development/STEREO-PLAN.md.
The calibration tool `stereo-calib` is the crate `iyakki-stereo-calib`; the session maths (`session`) is here. How to prepare the board: docs/development/STEREO-CALIB-PLAN.md.
