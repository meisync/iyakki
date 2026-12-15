# Old-look gaps for the next SDK apps (Home, Files, Chat): to list, not yet to build

Written 2026-11-28 after the Radio page was brought to the older tile's look (F-SDK-812). Nothing here is implemented.

**Important: the reference pictures are not usable yet.** `old-home.png`, `old-files.png`, `old-chat.png` (and the other `old-*.png` of the same set) in the reference folder all show the Radio page, not Home, Files or Chat. The gaps below therefore come from the pattern of the Radio comparison, not from a side-by-side of each app. Re-capture the old screens (and the SDK ones) before building; each item is a question to check, not a finding.

## What Radio needed (the checklist to apply to each app)

1. A background fill of its own that hides the screen's wallpaper (the old tiles let the wallpaper show). Check `c.gradient(area, ...)` or a full-pane rect at the start of `view`.
2. Cards with a glowing edge (`effects::glow_card`) where the old page had a lit panel.
3. A heading over a side list and counts beside its rows (`ListStyle::Nav`, `ListView::heading`).
4. Rows as cards with a number or icon, a bold first line, a second line and per-row buttons on the chosen row (`ListStyle::Cards`).
5. Buttons that carry their key in the label (`Search (/)`) and sit where the old page put them.

## Per app, to verify

- **Home**: tile grid and widgets: check tile cards (glow, number or icon, two text lines), the wallpaper showing between tiles, and the dock/header spacing. Home is built in `crates/iyakki-apps` (no `iyakki-app-home` crate yet), so also check whether it draws its own background.
- **Files**: `FilesView` list rows (old: card rows with a type icon, name, size and date lines, buttons on the chosen row), side list of places with a heading and counts, path bar placement.
- **Chat**: `crates/iyakki-app-chat` side list of conversations (heading, counts, chosen row tint), message cards and the composer panel, the background fill, the position of the send and attach buttons.

Next step for each: capture old and SDK screens at 1280x720 and 2560x1600, write the real gap list here, then reuse `ListStyle`, `glow_card` and the row buttons before adding new widget code.
