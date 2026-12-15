"""A virtual camera for the QEMU guest (F-SDK-4904): what the tile walk needs so that the CAMERA tile can be compared between the UI program and the old way.

QEMU 10 has no camera device model, so the guest gets a v4l2 loopback device and a feeder writes ONE test frame into it again and again; the tile then reads a frame the
same way in both ways of drawing. Nothing here talks to the host's real camera and nothing leaves the guest. Everything but `camera_present` is a pure function (no guest
needed), tested in dist/qemu/tests/test_virtualcam.py. A guest kernel without the v4l2loopback module cannot get a camera this way: `setup_commands` says so in its output and
`camera_present` stays False, so the walk reports "camera not compared" instead of passing silently (it never guesses).

To remove: delete this file, its test and the `virtualcam.camera_present` call in `check_live_tile_walk_record`; the walk goes back to reading IYAKKI_QEMU_CAMERA only."""
import re

WIDTH, HEIGHT = 320, 240
DEVICE = "/dev/video9"
LABEL = "IYAKKI-virtual"

# eight colour bars as (Y, U, V), the usual test card: white, yellow, cyan, green, magenta, red, blue, black
BARS = [(235, 128, 128), (210, 16, 146), (170, 166, 16), (145, 54, 34), (106, 202, 222), (81, 90, 240), (41, 240, 110), (16, 128, 128)]


def frame_yuyv(n=0, width=WIDTH, height=HEIGHT):
    """One YUYV 4:2:2 frame (2 bytes a pixel) of colour bars; frame `n` has a bright stripe on row `n % height`, so two frames of one run differ and a tile that
    shows the same picture twice is not showing a live camera. Deterministic: the same `n` is the same bytes."""
    if width % 2 or width <= 0 or height <= 0:
        raise ValueError("a YUYV frame needs an even, positive width and a positive height")
    out = bytearray()
    for row in range(height):
        for pair in range(width // 2):
            y, u, v = BARS[pair * 2 * len(BARS) // width]
            if row == n % height:
                y = 255
            out += bytes((y, u, y, v))
    return bytes(out)


def device_list_command():
    """The guest command that lists the video devices, one a line (nothing when there are none)."""
    return "ls /dev/video* 2>/dev/null"


def parse_devices(output):
    """The `/dev/videoN` lines of a command's output; anything else (prompts, errors) is ignored."""
    return [m.group(0) for m in re.finditer(r"^/dev/video\d+$", output or "", re.M)]


def setup_commands(frame_path="/tmp/iyakki-virtual-frame.yuyv", device=DEVICE, seconds=600):
    """The guest shell commands that make the loopback device and keep one frame flowing into it for `seconds` seconds, in the background. The frame file is written by the
    caller (`frame_yuyv`). A missing module is said in words and leaves no device."""
    n = int(device.replace("/dev/video", ""))
    if seconds <= 0 or n < 0:
        raise ValueError("seconds and the device number must be positive")
    return [
        "modprobe v4l2loopback video_nr=%d card_label=%s exclusive_caps=1 || echo 'virtualcam: the guest has no v4l2loopback module'" % (n, LABEL),
        "[ -e %s ] && (end=$(( $(date +%%s) + %d )); while [ $(date +%%s) -lt $end ]; do cat %s > %s 2>/dev/null || sleep 1; done) >/dev/null 2>&1 &" % (device, seconds, frame_path, device),
    ]


def vivid_command():
    """The guest command that loads the kernel's own test camera `vivid` (in the kernel tree, so no out-of-tree module): one video capture node that draws its own moving test
    picture, no feeder needed. A kernel without the module says nothing here; `camera_plan` then falls back to the loopback."""
    return "modprobe vivid n_devs=1 node_types=0x1 2>/dev/null"


def camera_plan(frame_path="/tmp/iyakki-virtual-frame.yuyv", device=DEVICE, seconds=600):
    """The guest commands in the order to try: `vivid` first; the v4l2 loopback and its feeder only when no video device exists after that (F-SDK-4904, lane K4)."""
    a, b = setup_commands(frame_path, device, seconds)
    return [vivid_command(), "ls /dev/video* >/dev/null 2>&1 || (%s)" % a, "ls %s >/dev/null 2>&1 && { %s; }" % (device, b.rstrip("&").rstrip()) + " &"]


def camera_present(s):
    """True when the guest `s` has a video device now (the guest answers; this never trusts a flag)."""
    rc, out = s.root(device_list_command())
    return bool(parse_devices(out))
