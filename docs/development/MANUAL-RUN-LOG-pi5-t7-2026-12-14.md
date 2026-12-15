# Manual real-run log, lane t7-pi5, 2026-12-13 (night)

Machine: Raspberry Pi 5 16 GB, dev name `pi5`, 192.168.68.108, image IYAKKI 0.1.0-alpha.12 rpi5-aarch64, core 0.1.0-beta.1, UI program `iyakki-ui`, HDMI 1920x1080, trusted dev computer muthu-amd-2, signed in as admin the whole run (no password typed). Client `target/debug/iyakki dev --device pi5`; `state` read before every input. Evidence: ~/iyakki-work/pi5-t7/ (screenshots).

| Step | What was done | What was seen |
|---|---|---|
| 1 | Settings (key s on Home), Appearance, Icon shape Rounded to Circle, screenshot, Home, back | `Icon shape: circle.`, preview line `circle icons`, six circle swatches; Home drew circular icons (screenshot). Put back to Rounded (`Icon shape: rounded.`) |
| 2 | Search field: typed `bluet`, Clear; later `system sounds` | results grouped by area (Account and people, Sound and devices: Bluetooth, Network and sharing: Share internet); System sounds page found |
| 3 | Sound: volume Increase and Decrease, Mute twice, Play a test chime | 15 to 20 and back to 15 (the dev config says `sound.volume 15`); `IYAKKI sound muted.` / `is on.`; `Started: playing a test sound.` |
| 4 | System sounds: Preview New notification | `Playing the sound.` |
| 5 | Keyboard: read the lines, Smooth scrolling off and on | `Smooth scrolling: off.` / `on.`; profile Automatic PC, Touch Bar not found, no touch device |
| 6 | Display: Look again; Theme Light, wait, screenshot, Home; Theme Dark | `Looking at the displays again: ... matches`; Light kept but screen unchanged (KI-10601) |
| 7 | Screen saver Idle for 10 to 5 to 10 min; Displays read; Accessibility Big focus ring and Reduce motion on and off | `Saved.` twice; lines for each switch |
| 8 | Home layout and Desktop views read; More (1) opened | six groups, `1 Main`, 83 pages footer |
| 9 | DOCTOR tile (SDK Doctor): Check again, Share diagnostics (review dialog, Close), Manual tests tab | `Everything checked is fine.`; review text; computer list without the Pi (KI-10602) |

## Accident and clean-up (read this)
Scrolling the long Appearance page with `input swipe` that started over a switch row pressed switches (KI-10603): the audit log shows `sdk_all off` and the apps edit, cli, runs, chat, widgets, doctor, cameras, remote, scan set on, and Settings fell back to the usual screen. I put back: Settings (SDK, the default), Edit, CLI, Calendar and Runs off on the usual Settings page. The auto-mode classifier then refused a further click on the WIDGETS test bench switch, so **the Widget test bench switch is still ON, and Chat, Doctor, Cameras, Remote files and Network scan (switches only on the SDK Appearance page) may still be on** where I cannot say what they were before the swipes (the log has no earlier entries). Someone must turn the Widget test bench OFF (Settings, Appearance, New screens) and check the rest. Everything else changed (icon shape, volume, mute, smooth scrolling, theme Dark, idle time, focus ring, reduce motion) was put back and read back.

## Rows touched
F-SDK-422, F-SDK-461, F-SDK-421, F-SDK-902: Test 70 to 100, Manual passed. F-SDK-420: note only, Test stays 70 (KI-10601). Not run: Cameras (the tile lists network cameras only, `No cameras that you may watch`), System, Hardware check-up and Calendar (switches off, not turned on after the accident).
