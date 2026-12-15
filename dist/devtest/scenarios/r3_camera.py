"""Round 3 device scenarios for the CAMERA app on a computer with a real camera (mbp-14-1 lane): a photo and a video are made, the files are
pulled and read. Loaded by builtin_scenarios.load_python_scenarios. Files made here are removed again in the restore (finally)."""
import os
import re
import struct
import subprocess
import tempfile
import time

import devui
from devui import Skip, scenario


def open_camera(t):
    t.dev.go_home()
    st = t.dev.state()
    if not st.button("group Media"):
        raise Skip("no Media group on Home in this build")
    t.dev.click("group Media")
    time.sleep(1.0)
    if not t.dev.state().button("CAMERA"):
        raise Skip("no CAMERA tile (no camera on this computer)")
    t.dev.click("CAMERA")
    return t.dev.wait_for(app="Camera", timeout=20)


def listing(t, folder):
    out = t.dev.run(["files", "ls", folder])
    return set(re.findall(r"\s(\S+\.(?:jpg|avi|png))\s*$", out, re.M))


def remove_new(t, folder, before):
    for name in sorted(listing(t, folder) - before):
        t.dev.run(["files", "rm", "%s/%s" % (folder, name)], retries=0)


def pull(t, remote, name):
    local = os.path.join(t.out_dir, name)
    os.makedirs(t.out_dir, exist_ok=True)
    t.dev.run(["files", "pull", remote, local])
    return local


def jpeg_size(data):
    """(width, height) from the first SOF marker, or None."""
    i = 2
    while i + 9 < len(data):
        if data[i] != 0xFF:
            i += 1
            continue
        m = data[i + 1]
        if 0xC0 <= m <= 0xCF and m not in (0xC4, 0xC8, 0xCC):
            h, w = struct.unpack(">HH", data[i + 5:i + 9])
            return w, h
        i += 2 + struct.unpack(">H", data[i + 2:i + 4])[0]
    return None


def wait_line(t, pattern, timeout=20):
    end = time.time() + timeout
    while time.time() < end:
        st = t.dev.state()
        m = re.search(pattern, st.text())
        if m:
            return st, m
        time.sleep(0.5)
    return t.dev.state(), None


@scenario("app-camera-photo-timer-mirror", devices=("real",), restore="timer back to Off, mirror back to its first state, the photo made here is removed (finally)",
          doc="F-CAM-07: on a computer with a real camera: timer 3 s delays the shutter by about three seconds, the photo is a real JPEG of the size the app says, mirror view switches, and the file lands in Pictures.")
def photo_timer_mirror(t):
    open_camera(t)
    before = listing(t, "Pictures")
    t.on_restore(lambda: remove_new(t, "Pictures", before), "remove the photo made here")
    st = t.dev.state()
    if not st.button("timer 3 s"):
        raise Skip("no timer buttons in this build")
    mirrored = "mirrored view" in st.text()
    t.note("mirror at the start: %s" % mirrored)
    t.shot("camera-start", st)
    t.on_restore(lambda: t.dev.click("timer Off"), "timer Off")
    t.dev.click("timer 3 s")
    t0 = time.time()
    t.dev.click("shutter")
    st, m = wait_line(t, r"Saved (photo-\S+\.jpg) in Pictures \((\d+)\S(\d+), (\d+) kB\)", timeout=25)
    took = time.time() - t0
    t.check("the photo was saved", m is not None, "no `Saved photo-...` line within 25 s")
    if m is None:
        return
    t.note("photo %s %sx%s %s kB after %.1f s" % (m.group(1), m.group(2), m.group(3), m.group(4), took))
    t.check("the 3 s timer delayed the shutter by two seconds or more", took >= 2.0, "saved after %.1f s" % took)
    t.shot("saved", st)
    local = pull(t, "Pictures/" + m.group(1), m.group(1))
    data = open(local, "rb").read()
    t.check("the file is a JPEG (starts FFD8, ends FFD9)", data[:2] == b"\xff\xd8" and data[-2:] == b"\xff\xd9", "first bytes %r" % data[:4])
    size = jpeg_size(data)
    t.check("the JPEG size is the size the app said", size == (int(m.group(2)), int(m.group(3))), "file %s, app %sx%s" % (size, m.group(2), m.group(3)))
    if devui.HAVE_PIL:
        from PIL import Image, ImageStat
        im = Image.open(local).convert("L")
        s = ImageStat.Stat(im)
        t.check("the picture is not one flat colour (a real camera picture)", s.stddev[0] > 2.0, "grey std %.1f mean %.1f" % (s.stddev[0], s.mean[0]))
    else:
        t.skipped_check("the picture is not one flat colour", "no PIL")
    # mirror view: the status line changes and changes back
    st = t.dev.state()
    t.dev.click("mirror")
    time.sleep(1.0)
    now = "mirrored view" in t.dev.state().text()
    t.check("the mirror switch changes the status line", now != mirrored, "mirrored was %s, is %s" % (mirrored, now))
    t.dev.click("mirror")
    time.sleep(1.0)
    again = "mirrored view" in t.dev.state().text()
    t.check("and back", again == mirrored, "mirrored is %s" % again)


@scenario("app-camera-video-avi", devices=("real",), restore="a recording still running is stopped; the video made here is removed (finally)",
          doc="F-CAM-08, F-CAM-07: Video tab, Record about three seconds, Stop: the app says how many frames it wrote; the AVI is pulled, is RIFF AVI with an MJPG stream, and its frame count and length agree with the line.")
def video_avi(t):
    open_camera(t)
    before = listing(t, "Videos")
    t.on_restore(lambda: remove_new(t, "Videos", before), "remove the video made here")
    if not t.dev.state().button("Video"):
        raise Skip("no Video tab")
    t.dev.click("Video")
    time.sleep(1.0)

    def stop_if_recording():
        st = t.dev.state()
        if st.button("shutter") and "Stop recording" in st.text():
            t.dev.click("shutter")
    t.on_restore(stop_if_recording, "stop a recording")
    t.dev.click("shutter")
    st, m = wait_line(t, r"Recording (video-\S+\.avi)", timeout=10)
    t.check("recording started", m is not None, "no `Recording video-...` line")
    t.shot("recording", st)
    time.sleep(3.0)
    t.dev.click("shutter")
    st, m = wait_line(t, r"Saved (video-\S+\.avi) in Videos: (\d+) frames, ([\d.]+) (kB|MB)", timeout=25)
    t.check("the video was saved with a frame count", m is not None, "no `Saved video-...` line")
    t.shot("saved", st)
    if m is None:
        return
    frames = int(m.group(2))
    t.note("video %s: %d frames, %s %s" % (m.group(1), frames, m.group(3), m.group(4)))
    t.check("at least 60 frames for three seconds or more at about 30 fps", frames >= 60, "%d frames" % frames)
    local = pull(t, "Videos/" + m.group(1), m.group(1))
    data = open(local, "rb").read(4096)
    t.check("the file is RIFF AVI", data[:4] == b"RIFF" and data[8:12] == b"AVI ", "first bytes %r" % data[:12])
    t.check("the video stream is MJPG", b"MJPG" in data, "no MJPG fourcc in the header")
    total = struct.unpack("<I", data[48:52])[0] if len(data) > 52 else -1
    t.check("the AVI header counts the frames the app said", total == frames, "header %d, app %d" % (total, frames))
    probe = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", local], capture_output=True, text=True) \
        if subprocess.run(["which", "ffprobe"], capture_output=True).returncode == 0 else None
    if probe and probe.returncode == 0 and probe.stdout.strip():
        dur = float(probe.stdout.strip())
        t.check("the length is about the time recorded (2 to 8 s)", 2.0 <= dur <= 8.0, "%.2f s" % dur)
    else:
        t.skipped_check("the length by ffprobe", "no ffprobe here")
