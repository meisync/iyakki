# Manual run log, lane sdk70b, 2026-12-17

Machine: Mac mini 2018 (Macmini8,1), dev home `dev-home-macmini-disk`, device `macmini-disk`, pack 1216k, image 0.1.0-beta.1 built 2026-12-17, 3840x2160, signed in as the admin account, dev mode (trusted computer). Dev client: `iyakki dev --home dev-home-macmini-disk --device macmini-disk`. Pictures: `~/iyakki-work/sdk70b-evidence/`. Every input step began with `dev state` (app and focus); nothing was typed into Home or a secret field.

## F-SDK-17 (UI SDK drawing and input) 50 to 70

Settings, Appearance, `Runs (new screens, experimental)` on; Home, Build, RUNS (an SDK app drawn by the UI program).
1. `dev surface 360x740`: RUNS drew the list at the compact size (rows of 326x14, a Minimize button, touch-sized controls; `s360.png`). `dev state --widgets` listed 48 controls with role and name (the hit regions: button `Refresh`, field `Search`, items named by their text).
2. A tap on a row opened the run and the text wrapped to the narrow pane (`d8fbc886f06f`); a tap on `Back` came back; a swipe (180,600 to 180,200) scrolled the list two rows.
3. `dev surface 800x480` and `1280x720`: the app drew a run page; 18 and 19 controls, none outside the surface (checked from the control list), pictures `s800x480.png`, `s1280x720.png`.
4. `dev surface reset`; Runs toggle put back OFF (Widget test bench was never touched, stays off).
Not run: 3x text on the device, a long press that has an effect, pinch, drag and drop, the display-list record and replay on the device (a test matter), the browser or client renderer.

## F-SDK-7908 (RUNS right-click menu) found failing, Test stays 50

RUNS, a run open (`2e62ed4dbd01`): `dev input rightclick 600 143` over the record text, and again at 900 170. Both times the only menu was the shell's, one entry `Clipboard history...` (`rc1.png`); no `Copy` or `Select all` of the app. Escape closed it. Ctrl+A then Ctrl+C gave no status line in the state dump this time (not conclusive; 2026-12-15 lane r13 saw `Copied the selection.`). KI-36000.

## Left on the device
The Runs toggle was put back off. The Settings search box still holds the word `Runs`. Nothing else was created.
