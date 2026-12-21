# Manual run log, lane apps85c, 2026-12-17

Machine: Lenovo 82WM (dev name lenovo-105), pack 1216m, dev client, trusted dev computer. Goal: raise APPS Test 50 to 70 by real runs.

Finding first: the APPS group has only three rows at Test 50 (F-SDK-3604 and F-SDK-7701 VOICE, F-SDK-1064 LAB). Everything else is at 70 or above, so a raise needs a full run (100).
- F-SDK-7701: needs the microphone and the speech engine; not run.
- F-SDK-3604: parity with the older tile, which is deleted; not run.
- F-SDK-1064: LAB shows `Model: none available` (no picture model on this Lenovo today, and Settings, Models is off limits); nothing to draw. Not run. Stays 50.

What was run instead (rows at 70, none raised):
- SYSTEM (F-SDK-910, F-SDK-981): Hardware tab lists the machine (KI-8400 not seen today); Processes by processor lists real processes; By service gives one group `host` with 251 processes (KI-8401 still there).
- FLOWS graph (F-SDK-1160): finger drag of a box, wheel zoom, pinch, pan, minimap, Add Command, arrow chosen, Condition, Unlink and Undo, Connect, Copy and Paste, Tidy, drag from the Join handle, Save, Publish, Run, run Graph and Timing. Not run: arrow keys and Tab, Redo, the moving dash, goldens. Stays 70. The test flow was deleted again.

Not raised because each row names parts that were not run (goldens, skins, models, people). No new bug filed. A mouse-path drag of a box did not move it (finger drag did); unproven, not filed.

Left the Lenovo at Home, nothing open, no test files.
