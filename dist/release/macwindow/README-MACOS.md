# IYAKKI in a window (macOS, experimental)

This folder runs the IYAKKI shell as an ordinary program in a window on a Mac (Apple Silicon or Intel). It is the quickest way to
look at IYAKKI on a Mac; it is not the operating system image. EXPERIMENTAL: it was started and checked on two Apple Silicon Mac minis
(see `docs/MACOS.md`); Intel Macs and older macOS versions were not tried.

## Run it

    tar xzf iyakki-window-*-macos-universal.tar.gz
    cd iyakki-window-*-macos-universal
    ./run-window.sh

The first start asks you to create the administrator account.

## Gatekeeper (important)

The program is ad-hoc signed and NOT notarized by Apple. A file downloaded in a browser carries the quarantine flag and macOS may say it
cannot be checked. Either right-click `iyakki-desktop` and choose Open once, or run

    xattr -d com.apple.quarantine iyakki-desktop run-window.sh

`curl` downloads carry no quarantine flag. Check the file against `SHA256SUMS` from the download page before you run it
(`shasum -a 256 -c SHA256SUMS --ignore-missing`).

## What it does and does not do

* It shows virtual disks only, never your Mac's drives. Data is kept in `~/Library/Application Support/iyakki-dev`.
* The browser is the built-in reader (no full web engine). Not available on a Mac: Linux apps, VPN, hotspot, Bluetooth, USB, cameras,
  real disk management, the microphone, the wake phrase.
* Models: install Ollama on the Mac (https://ollama.com/download); IYAKKI finds it on 127.0.0.1:11434 when an administrator signs in.

Licence: Apache-2.0.
