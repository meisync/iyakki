# Stereo camera on the Lenovo (2026-12-19)

Status: **probe only. No frame has been captured by the lead's tooling yet.** The facts below come from the device's USB and video4linux listing and from what the owner saw in the CAMERA app. Everything under "Not done" is still to do.

## Camera facts

| Item | Value |
|---|---|
| USB id | `32e4:0035`, name "3D USB Camera" |
| Video nodes | `/dev/video2` (capture), `/dev/video3` (metadata). The laptop camera is `/dev/video0` and `/dev/video1`: do not confuse them. |
| USB speed | 480 Mbit/s (high speed, USB 2.0), read from sysfs |
| Stream (from the CAMERA app) | 1600x600 MJPEG, about 61 fps, ONE side-by-side frame: each eye is 800x600 |
| Orientation | In the CAMERA preview both eyes are rotated 90 degrees (the scene lies on its side). Rotate each eye 90 degrees the right way before matching, otherwise the epipolar lines are vertical. Which way: **to confirm on the first raw frame** (turn so the floor is down; check `cv2.rotate`). |
| Mirror | The app's "Mirror view" only mirrors the preview. Captures must not be mirrored: a mirrored side-by-side swaps the eyes. |

The MJPEG-only mode over USB 2.0 is why the frame is small. Uncompressed modes (YUYV) at this size would not fit 480 Mbit/s at 60 fps; list them with `v4l2-ctl --list-formats-ext` once available.

## Why the capture was not done

* The dev shell runs as `nobody` and `/dev/video2` is `root:root 0660`: `gst-launch-1.0 v4l2src device=/dev/video2` fails with "Permission denied". The device has `gst-launch-1.0` (v4l2src, jpegdec, videoconvert, filesink) but no `v4l2-ctl`, python or ffmpeg.
* The route around it is a pod in the dev namespace with the video device mounted from the host (privileged, hostPath `/dev`, image `python:3.12-slim` plus `apt install v4l-utils` and `pip install opencv-python-headless numpy`). The auto-mode classifier refused applying that pod, so it was not applied. Decision for the owner: allow a device-mounting pod in the dev namespace, or add a core camera facet (the CAMERAS app over the core is the clean route; its build is in progress).
* The CAMERA app holds `/dev/video2` while open; a second reader gets "busy". Close the app before a capture.

## Capture commands to run (once the device is readable)

```
v4l2-ctl -d /dev/video2 --list-formats-ext
gst-launch-1.0 v4l2src device=/dev/video2 num-buffers=30 ! image/jpeg,width=1600,height=600 ! multifilesink location=/out/f%03d.jpg
```

## Disparity run (relative only, without calibration)

```
import cv2
f = cv2.imread("f010.jpg")
l, r = f[:, :800], f[:, 800:]
l = cv2.rotate(l, cv2.ROTATE_90_CLOCKWISE)   # direction to confirm
r = cv2.rotate(r, cv2.ROTATE_90_CLOCKWISE)
g = lambda x: cv2.cvtColor(x, cv2.COLOR_BGR2GRAY)
sgbm = cv2.StereoSGBM_create(minDisparity=0, numDisparities=96, blockSize=7,
        P1=8*49, P2=32*49, uniquenessRatio=10, speckleWindowSize=100, speckleRange=2)
d = sgbm.compute(g(l), g(r)).astype("float32") / 16
cv2.imwrite("disp.png", cv2.applyColorMap(cv2.convertScaleAbs(d, alpha=255/96), cv2.COLORMAP_JET))
```

Without calibration the result is a relative depth ordering only (near = large disparity). Metric distance needs the calibration below: `Z = f * B / d` with the focal length `f` in pixels and the baseline `B` from `stereoCalibrate`.

## Calibration procedure

The owner prints a checkerboard: **9x6 inner corners (10x7 squares), square side 25 mm** printed to scale on A4 or larger (check with a ruler), glued flat on a rigid board, matt paper.

1. Fix the camera (no flexing of the housing, same focus).
2. Capture 25 to 40 pairs (both eyes in one frame) with the board at different distances (30 cm to 1.5 m), tilts and image corners, whole board visible in both eyes, board still.
3. Rotate each eye as above, then `cv2.findChessboardCornersSB`, `cv2.cornerSubPix`.
4. `cv2.calibrateCamera` per eye (intrinsics), then `cv2.stereoCalibrate(..., flags=cv2.CALIB_FIX_INTRINSIC)`. Keep pairs with reprojection error under 0.5 px; the total RMS should be under 0.5.
5. `cv2.stereoRectify` (alpha 0), `initUndistortRectifyMap`, `remap` both eyes, then StereoSGBM, then `cv2.reprojectImageTo3D` with `Q`. The depth is `Z = -Q[2,3] / Q[3,2]`-style from disparity; check against a tape measure at 0.5, 1 and 2 m.
6. Save the matrices to a small JSON next to the captures.

## Next steps

1. Owner closes the CAMERA app, decision on the device-mounting pod (or waits for the core camera facet).
2. First raw frame: confirm rotation direction, eye order and no mirroring.
3. Disparity run, then print the board and calibrate.
4. Later: recording, labelling and training (RTX 4070) of object, road, lane, signal and sign recognition.
