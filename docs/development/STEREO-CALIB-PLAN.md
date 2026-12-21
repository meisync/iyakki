# Stereo camera calibration on the Lenovo (plan, 2026-12-19)

Goal: calibrate the Lenovo's "3D USB Camera" (32e4:0035, one side-by-side frame of 1600x600, 800x600 per eye, both eyes turned a quarter turn) with the owner's checkerboard, through the core, with the person's consent. Rows: F-STEREO-03 (maths), F-STEREO-07 (tool), F-STEREO-08 to F-STEREO-10 (planned).

## 1. Preparing the board (for the owner)

The owner's hand-drawn board is 7 x 11 squares of 25 mm, which is 6 x 10 INNER corners (the points where four squares meet). That board looks the same when turned by a half turn (both opposite corner squares have the same colour), so the left and the right eye could number the corners from opposite ends and the calibration would be wrong without any error showing. The tool refuses such a board and says so. Two ways to fix it:

* **Cover one row of squares** with plain paper (a strip the width of the board, one square high, the same colour as the paper around the board), so the board is 7 x 10 squares = 6 x 9 inner corners. Run the tool with `--cols 9 --rows 6` (the order does not matter, the tool accepts the board turned a quarter turn). Cover a column instead of a row if that is easier: 6 x 11 squares = 5 x 10 inner corners, `--cols 10 --rows 5`.
* Or print a board with an even number of squares one way and an odd number the other (for example 10 x 7 squares = 9 x 6 inner corners).

Rule: inner corners across plus inner corners down must be an odd number. The first corner is the one with a DARK square outside it; the tool finds it by itself.

Other things that matter more than the exact size:

* Squares exactly 25 mm: measure with a ruler over the whole board (not one square). Squares drawn 0.6 mm out of place (2.4 percent) move the pair's rotation by about 1.4 degrees in our synthetic test while the error stays low (0.4 px), so the baseline stays right but the rotation is not to be trusted. A printed board is better than a hand-drawn one; a hand-drawn one is fine for a first try.
* Flat and rigid: glue it on a board; a bent sheet gives a wrong lens.
* Matt, dark black on white, even light, no glare. The whole board, with a white margin of about one square, must be inside BOTH eyes.
* 15 to 25 pairs (the tool needs 5 and warns below 10): near and far (30 cm to 1.5 m), tilted left, right, up and down, in the corners of the picture, the board held still. Do not only hold it straight on.

## 2. What exists now

* `iyakki-stereo::calib` (F-STEREO-03): corner finder, one lens, the pair. New: `BoardSpec::is_ambiguous`, `find_corners_checked` (says `Ambiguous` or `NotFound`; `find_corners` returns nothing for an ambiguous board instead of a guessed order).
* `iyakki-stereo::session` and the command `stereo-calib` (crate `iyakki-stereo-calib`, F-STEREO-07):

```
stereo-calib --cols 9 --rows 6 --square-mm 25 [--out stereo-calibration.json] LEFT_DIR RIGHT_DIR
stereo-calib --cols 9 --rows 6 --square-mm 25 --rotate 90 [--swap-eyes] --side-by-side FRAMES_DIR
```

  It reads PNG and JPEG (PNG through tiny-skia, JPEG through the browser engine's decoder `iyakki-web`; no new dependency), finds the board in both eyes of every pair, lists which pairs it used and why it did not use the others, calibrates, prints the reprojection error per lens and for the pair, the baseline in mm and the rotation (one angle and about x, y, z), and writes the JSON file only when the calibration worked. With `--side-by-side` the pictures are the camera's 1600x600 frames: the tool splits them, turns each eye (`--rotate`, clockwise) and can swap the eyes. Which way to turn is not yet known for the Lenovo's camera: confirm on the first frame (the floor must be down in the eyes).
* The core's camera facet (`iyakki-core-api::cameras`, F-SDK-161/162): the 3D camera is one USB camera of the hub, listed by `Cameras::list`; a view asks a card; `Cameras::snapshot` asks a card EVERY time and saves ONE JPEG (the camera's MJPEG frame as it is, privacy masks applied) in the person's Pictures; the chat tool `camera_snapshot` (F-CAM-17) does the same by chat.

So today, without any new code, a capture is possible by hand: for each pose, one `camera_snapshot` (or the Snapshot button of CameraView), answer the card, move the board; 20 to 25 cards. Then move those JPEGs from Pictures into a new folder and run `stereo-calib --side-by-side THAT_FOLDER --rotate 90 ...`. It works but it is slow and the pictures sit among the person's other pictures.

## 3. What is missing (planned rows)

* **F-STEREO-08**: a core call that saves a series: ONE card ("Save 20 pictures from 3D USB Camera in Pictures/stereo-calibration-DATE?"), then N newest full-size frames with a pause (default 2 s) so the person can move the board, a counter event per picture, a stop, a limit (at most 60 pictures, a folder of its own, never overwriting). It is a new `CamAction` (`SnapshotSeries`) and a method of `Cameras` with a refusing default, the real work in `iyakki-agent::embedcameras` beside `do_snapshot`, a fake in `iyakki-core-fake`, the socket carriage for the UI program. Not done here: it changes a public enum and the contract (`CamAction` is matched in several crates) and needs tests in four crates plus the UI program's wire; that is more than a small piece, and it must be tested on the real camera path.
* **F-STEREO-09**: chat tools `stereo_capture_series` (asks) and `stereo_calibrate` (asks; runs the session maths in the agent on a folder, no shell). Rule: everything is reachable by chat.
* **F-STEREO-10**: the calibration kept per camera by the core (a JSON reader in `iyakki-stereo`, a store keyed by camera and eye settings) so the rectifier and the STEREO app use it. The JSON written by F-STEREO-07 has format `iyakki-stereo-calibration-1`.
* The sharpness check and a live hint ("board not fully seen", "hold still") of the wizard in F-STEREO-03 stay with the STEREO app (F-STEREO-02).

Everything goes through the core: the UI program never opens the camera; the app asks `Cameras`, the person allows the card, the core saves the files.

## 4. What the owner and the Lenovo do next

1. Owner: cover one row of the board (section 1) and measure a square.
2. Lenovo (when the other lane lets go of it): with the CAMERA tile closed, take 20 to 25 pairs with `camera_snapshot` / the Snapshot button of CameraView in the CAMERAS app (each asks a card), moving the board between pictures. Copy the JPEGs into a folder on this PC or a Mac (the paired dev client's file copy).
3. Run `stereo-calib --side-by-side FOLDER --rotate 90 --cols 9 --rows 6 --square-mm 25` (try `--rotate 270` if the tool finds no board: the eyes are turned the other way). Check: the error per lens under 0.5 px, the baseline near the real distance between the two lenses (measure it with a ruler), the rotation under a degree or two.
4. First real run decides the rotation direction and the eye order; record it in STEREO-CAMERA-LENOVO.md.

## 5. Update 2026-12-19 (series tool and guide)

* Built: `stereo_capture_series` (F-STEREO-08/09, `Hub::snapshot_series`): one card, 1 to 60 full-size pictures (default 25) with a 2 to 10 second pause into `Pictures/stereo-calibration-DATE`, counter line `Picture 7 of 25 - move the board` as a status event to open views, `Hub::series_cancel`. Chat start: "Take 25 stereo calibration pictures with the 3D USB Camera" (a small window reaches it with `more_tools camera`).
* Built: `iyakki-stereo::guide` (F-STEREO-03): printable board (default 7 x 10 squares, 25 mm, A4 or Letter), `Guide` (auto-take when the whole board is in both eyes, still, and the pose is new; hints; why a frame is refused; 28 pairs), `result_words`.
* Planned: F-STEREO-11 (one-card guided session in the core, store per camera, chat phrase) and F-STEREO-12 (the screens in the STEREO app wizard, stop button and counter text). Lesson from the first real shots: the board looked only about 80 px wide in an 800 px eye, so no corners were found; it should look a third to half of an eye.

## 6. Update 2026-12-19 (guided calibration in the STEREO app)

Built in the lane stereo-app-merge, on fakes and synthetic boards only (no real camera yet, KI-6569):

* **Open it.** The STEREO tile sits in the Media group beside CAMERAS (F-CAM-31). In the UI program it reaches the core over the socket
  (`stereo` domain, F-CAM-34).
* **On the screen.** Calibrate page (F-STEREO-12): the instructions, then Print board, which saves
  `Documents/stereo-board-7x10-25mm-a4.svg`; print it at 100 percent and measure one square. Then ONE Start and the core's ONE card. After
  that the app shows `Taken k of 28`, what to change and why the last picture was refused, plus Stop. At the end it gives the result in words
  (baseline mm, focal, error px) with Take more. The Advanced fold is the only place to change the board or the count.
* **In the core.** F-STEREO-11: after the yes, a thread feeds the allowed camera view to `Guide::feed`. It keeps the taken pairs in memory
  only and calibrates with `calibrate_session` (the lens model is picked by itself). It keeps focal and baseline for the person and the
  camera in `data/stereo-calibration/<person>.json` (F-STEREO-10; distortion is not used yet, KI-6571).
* **By chat.** `stereo_board_print` (asks), `stereo_calibrate_guided` (asks; its card is the one card; `stop` ends it) and
  `stereo_calibrate_status` (free).
* **Hints for the Lenovo's 800 x 600 eyes** (F-STEREO-13):
  * the board should look 266 to 400 px wide (a third to half of the eye);
  * a refused picture names the eye that missed it, or says the picture is too dark or flat;
  * tilt only up to about 30 degrees, and keep the board off the very edge.
