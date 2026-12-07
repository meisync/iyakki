# The lean writer (`iyakki-usbwrite`, row F-SDK-9935)

Owner decision 2026-12-03: one image for all x86_64 computers, one for the Raspberry Pi 5, one for the KV260, and a helper that makes a USB disk from the lean image. This is that helper.

**Person-run only.** It erases disks, so it has no chat tool and nothing in the chat agent, the core or the shell calls it. Keep it that way.

## Use

```
iyakki-usbwrite list
sudo iyakki-usbwrite write lean.img.zst sdb
```

* `list` shows the removable USB whole disks that may be written, then every other disk with the reason it is not offered.
* `write IMAGE DISK` takes a raw `.img` or an `.img.zst` (written decompressed). An `.img.xz` is refused in words: run `xz -d` first (the workspace has a zstd decoder, no xz one).
* It reads the image once to measure it (size and SHA-256), checks the disk, shows what will be erased (model, size, every partition) and waits for you to type the device name (`sdb` or `/dev/sdb`). Anything else, or an empty line, writes nothing. There is no `-y`.
* It writes in 4 MiB blocks, prints a plain line at every ten percent, fsyncs, drops the page cache (best effort) and reads the disk back, comparing block by block and by SHA-256. The last line is `verified: ...`; on a mismatch it fails with the first differing byte offset and a non-zero exit. A failed run never prints `verified`: do not use that disk.
* Writing a disk needs administrator rights.

## What it refuses, and why

| Refused | Why |
| --- | --- |
| a disk with any mounted filesystem or swap on it (the disk of `/` included) | never erase the running system or something in use |
| loop, device-mapper, RAM, zram, md, nbd, optical, floppy devices | not a USB stick; never overridable |
| a disk with another device on top (encryption, LVM: `holders`) | it is in use by something else |
| a disk with no medium (size 0) | nothing to write |
| a disk not flagged removable or not on the USB bus | an internal drive; only `--allow-non-removable NAME NAME` with the exact name typed twice lifts this, and only this |
| an image larger than the disk | it would be cut off |
| a partition name (`sdb1`) or a path with `..` | only whole disks |

The rules are checked again right before the write, so a disk mounted while you read the question is still refused.

## Not done

macOS prints "not yet" (use `diskutil unmountDisk` and `dd`). No download of the image, no xz, no check that the written stick boots.

## Test

`mcargo "$PWD" test -p iyakki-usbwrite`: 29 tests on fakes (a sysfs tree in a temp folder, a regular file as the disk): the refusal rules, the typed confirmation, the write, the verify including a corrupted write and a short disk, the progress lines. The environment variable `IYAKKI_USBWRITE_TEST_YES=1` skips the question for tests only; do not use it by hand.

## Manual check list for a real stick (Manual needed)

1. `iyakki-usbwrite list` on a machine with the stick in: the stick is offered, the internal disk and the disk of `/` are listed as not offered.
2. `write` with the wrong name typed: nothing is written. With `sdX` of the system disk: refused.
3. A full write of the lean image to a stick at least as large as the image: ends with `verified`.
4. Unplug the stick during a write: the run fails loudly, no `verified`.
5. Boot a machine from the stick (Mac mini, Lenovo, HP for x86_64).
6. The page-cache note: when run without root the cache is not dropped and the tool says so; check the read-back as root.

## Progress lines and the install.sh menu (2026-12-04)

`write` takes three optional flags: `--progress-file PATH` (a FIFO or file, opened for appending), `--progress-fd N` (opened as `/dev/fd/N`; `sudo` closes other descriptors, so `install.sh` uses the file form) and `--quiet-progress`. With a progress channel the writer sends one line at every whole percent: `PROGRESS <phase> <percent> <done_bytes> <total_bytes>`, phases `write`, `flush` (once, no percentage: the last fsync can take minutes), `readback`, then `PROGRESS verified 100 ...`, or `PROGRESS failed 0 0 0 <reason>` after a failure. The channel is opened before the typed question and nothing is sent before the person has typed the disk name. `--quiet-progress` (only with a channel) leaves out the writer's own 10 percent lines, the flush and read-back notes and the `verified:` line, because `install.sh` draws them; the question, `writing ...` and every error stay. Without the flags the output is the same as before. The code is shared (`ProgressSink`, `LineProgress`, `run_write_progress` in `lib.rs`), so Linux, macOS and Windows get it; `install.sh` itself is Linux and macOS only.

`install.sh` on a terminal (stdin and stdout a terminal, `TERM` not `dumb`, `IYAKKI_PLAIN` not 1): disk menu (Up/Down, j/k, Ctrl-N/Ctrl-P, Enter, `r` refresh, `q` or Esc stop), a confirmation screen whose first item is `Cancel`, then the writer, which still asks for the typed name; `curl -#` for the big downloads with `downloading NAME (n of m)`; one redrawn bar line from the PROGRESS lines. Only a writer whose usage text names `--progress-file` gets the bar flags; an older one is run as before. The terminal is restored (`stty` settings, cursor) on every exit including Ctrl-C. A `kill -TERM` aimed at the shell alone takes effect only after the next key (a shell runs its trap after the foreground `dd`); a terminal closing (SIGHUP) or Ctrl-C is immediate. Tests: `python3 dist/release/test-install-tui.py` (run from `test-install-sh.sh`; pty-driven, fake writer, 77 checks) and the 7 tests in `tests_progress.rs`.
