# SDK Settings UX audit (2026-12-03)

Read-only audit for lane ux1 (branch `lane-ux1-settings-audit`, from `release/alpha.14`). No code was changed. Strings are quoted from the crates as they are written (golden frames where a golden exists, source otherwise). The ten principles are the owner's list, written here in our own words; no third-party design skill was installed or copied.

## What was looked at

* Golden text frames (decoded from the `text` draw commands):
  * `crates/iyakki-app-settings-developer/tests/golden/developer_800x480.txt` (Developer mode page)
  * `crates/iyakki-app-settings-look/tests/golden/material/appearance-material-light-1280x900.txt` (Appearance)
  * `crates/iyakki-app-store/tests/golden/settings-more-800x480.txt` (Store, Settings tab)
  * `crates/iyakki-shell/tests/golden/look-live/material-gold-settings.txt` (the left list of the classic-style screen, "92 of 92")
* No golden exists for Overview, Account, Vault, Models, Agents, Network, Bluetooth, Display, Sound, Firewall, Storage, System update, Check-ups or Desktop widgets. For those the audit uses the panel source strings (named per finding). Treat those findings as "from source, not yet seen on a screen".
* The host: `crates/iyakki-app-settings/src/lib.rs` (tree, view, hint), `registry.rs`, `crates/iyakki-settings-panel/src/lib.rs` (panel contract).
* Shared pieces: `crates/iyakki-ui-sdk/src/size.rs` (type scale, targets), `tokens.rs` (spacing), `canvas.rs` (fit), `treeview.rs`, `formrows.rs`.

## Facts that shape the fixes

* The host's left list is built from the 16 area crates (`lib.rs` `rebuild()`, `area_label` = `pretty(area)`). The headings a person sees are therefore area ids: "Netservices", "Sound keys", "Firewall shares", "Cluster", "Sound-keys" style names. The `GROUP` constants ("Account & people", "Apps & AI", "Display & sound", "Network & sharing", "Developer", "System") are only search keywords, not headings.
* Declared pages: 76 (the `PAGES` constants of the 16 areas added up). The owner's "92" is the classic list counter ("92 of 92" in the shell golden). Both numbers are in the doc so the grouping below can be checked against either.
* The tree has no cap and no "more" row (`treeview.rs` has no such code).
* Shared row code exists (`formrows.rs`: `FormRow::switch / check / radio / slider / stepper`, `with_help`), but only 4 of the 16 area crates use it (`developer`, `look`, `screen`, `sound-keys`, each in part). The other areas draw their own rows: eight area crates carry a `kit.rs` copy (six different versions; three of the eight are identical) and several carry a `draw.rs` helper set.
* Spacing tokens are `SPACE_BASE = [2, 4, 6, 8, 12, 16]` (`tokens.rs:67`): there is no 24 step.
* Touch minimum is 44 but the pointer minimum is 24 (`size.rs:21-23`). The Store golden draws its buttons 24 high; the Developer golden draws 30 high. Two heights on two pages.
* `fit()` in `canvas.rs:273` cuts text with an ellipsis; helper lines and fingerprints go through it.
* The classic screen (`crates/iyakki-apps/src/apps/settings_*.rs`) holds copies of several of the same strings. Fix the SDK crates; do not fix the classic copies.

## Type and spacing as drawn in the goldens

| Role | Size and weight seen | Where |
|---|---|---|
| Page title | 17 bold | Store "Store" (golden) |
| Section heading | 12 bold, brand blue, capitals (Store); 14 bold (Developer "At a glance"); 17 bold (Developer "Install and run apps ...") | Store, Developer |
| Row name | 15 bold, or 14 bold | Store "Built-in catalog" 14, "Switch off Main catalog" 15 |
| Helper line | 13 regular, muted | Store, Developer |
| Body sentence | 14 regular | Store "The catalog is shown ..." |
| Status line | 17 bold, amber | Developer "Developer mode: on (port 7700) ..." |

Result: five sizes and only two weights for four roles. The 17 bold of a section heading and of a status line are the same, so the eye cannot tell them apart. Control heights: 24 (Store) and 30 (Developer).

## Ten principles: worst offenders

### 1. One clear purpose per page, with a heading that says it

* Developer mode page (`developer.rs`, golden `developer_800x480.txt`): one page holds At a glance, install apps, a developer-mode switch, pairing, a pairing code, the scopes of each paired computer, web service calls, core contract channels, restart grants, the firewall, a trusted-computer switch and open sessions. Nine purposes under one title "Developer mode".
* Appearance (`appearance.rs`, golden `appearance-material-light-1280x900.txt`): Look, Background, Type, Icons, Launcher, Dock, Top bar and the "Experimental versions on the UI SDK" block share one page; the page title is "Appearance".
* Store, Settings tab (`crates/iyakki-app-store/src/settings.rs`, golden `settings-more-800x480.txt`): catalogs, private store, discover, updates, licences and keys, and a daily check, all on one tab.
* Overview (`crates/iyakki-app-settings-system/src/overview.rs`): status, actions ("Change my password", "Choose the AI model", "Share diagnostics") and a search prompt on one page.

### 2. Visual hierarchy: four different roles, not five rows of one weight

* Classic-style left list (`material-gold-settings.txt`): group headings "Account", "Data", "People", "System" are drawn 15 regular, the same as the pages under them. Only the indent (x 46.5 against 69) tells them apart.
* Developer golden: "At a glance" (14 bold), "Install and run apps from your own computer" (17 bold), "Developer mode: on (port 7700), switches off after 4 h" (17 bold amber), "Pair a computer (tap the code to copy it)" (17 bold). The section headings and the status line share one style.
* Store golden: capitals in blue at 12 bold for "CATALOGS", "PRIVATE STORE", "DISCOVER", "UPDATES", "LICENCES AND KEYS" against row names at 15 bold. Group labels are smaller than the rows they group.
* Store golden: the title "Store" is 17 bold; the tabs "Discover", "Installed" are 15 bold, the same as the rows under them.

### 3. A row is a label, one muted helper line (about 90 characters), one control, in one place

* Developer golden: "Allow restarts from this computer without asking (until developer mode is switched off; restart and switch-off only, every use is logged). Tap to stop." is about 160 characters over two lines, plus a tap instruction.
* Developer golden: "Firewall: only the address of each paired computer is let in (default). Tap to allow the whole network of each paired computer (any computer there could then reach the port; only paired keys can act)." is about 200 characters over two lines, and the whole block is the control.
* Developer golden: "[x] debug look at the screen and logs" and "[ ] files read and write files" are checkboxes drawn as text; the label has no separate control.
* Appearance golden: "Every app with a version on the UI SDK opens it at once; each app can still be switched back on its own row." is about 110 characters.
* Appearance golden: the same line "The bell, what needs you, Settings, your account and power always stay." appears under five different rows (Clock, Battery, Network, Volume, Apps button).
* Store golden: "Off: nothing is asked unless you press Check for news." is a helper with no row: the control "Daily check: off" is a button beside nothing.

### 4. Plain words

* Developer golden and source: "[x] debug", "[ ] files", "press u", "(h)" for hours, "tap to change (h)", "(tap: none, reading only, all)".
* Appearance: "EDIT version (experimental)", "CLI version (experimental)", "RUNS full screen version (experimental)", "Experimental versions on the UI SDK". "UI SDK" and "version" mean nothing to a person choosing a look.
* Check-ups (`crates/iyakki-app-settings-system/src/checkups.rs`): "DOCTOR has not run yet", "Last DOCTOR run", "Widget evidence run".
* Store (`settings.rs`): "Trusted key: {label} ({short}…)", "IYAKKI release keys: none pinned in this build yet, so only built-in items are Official.", "Revocation list: {}".
* Updates (`crates/iyakki-app-settings-data/src/updates.rs`): a row label "system_url (store)" (an internal key), "WRONG signature", "Folder (a USB stick shows up under /media or /run/media)".
* Assistant (`crates/iyakki-app-settings-agents/src/assistant.rs`): "Waiting: when the assistant says it will report back", "Stall limits (an administrator changes them)", "Assistant preset: a way of working a bundle brought (yours to choose)".
* Sentences that send the person to the screen they are on: Bluetooth (`crates/iyakki-app-settings-network/src/bluetooth.rs`): "Scanning, pairing and the answer to a pairing are done on this page: open Bluetooth and press the key there." and "Pairing waits for the person on this page: a number or a passkey is never said in the chat." Both are on the Bluetooth page.
* Dead-end pointers: agents (`crates/iyakki-app-settings-agents/src/agents.rs`): "The system vault is locked or empty. Add the key in Settings → Vault first." Where it leads, the button "Open the Vault page" already exists in the same crate; the sentence should be the button.
* Key letters as instructions: "Choose a paired Bluetooth device first (Up/Down).", "Choose an update first (f to pick a folder, s to look again).", "it is stopped: press s to start it" (`crates/iyakki-app-settings-firewall-shares/src/shares.rs:359`), "A custom agent is removed with R (or edited with e)." (agents).
* Host hint (`crates/iyakki-app-settings/src/lib.rs:33`): "Esc back · type to search · Enter opens a page".
* Host (`lib.rs:175`, `:513`, `:517`): "classic Settings", "opens in the classic Settings.", "Open in the classic Settings". The word "classic" names an old screen the person has never seen.

### 5. State by form and words, not by colour alone

* Developer golden: a red `[x]` ("shell run commands", "power restart or switch off"), an amber `[x]` ("debug") and a grey `[ ]` ("files"). Red is used for "on and dangerous" here, while the amber line "the firewall blocks the developer port ... Allow" is a question, so the colours do not carry one meaning.
* Developer golden: the colour of the status line "Developer mode: on" is amber, which the same page also uses for a question ("the firewall blocks the developer port ... Allow").
* Store golden: the state of a catalog is "Switch off Main catalog" (a verb), not a switch. The state is only the verb.
* Store golden: "Daily check: off" is a button whose text is the state.

### 6. One spacing rhythm (4 / 8 / 16 / 24)

* `tokens.rs:67`: `SPACE_BASE = [2, 4, 6, 8, 12, 16]`. The scale has no 24 and includes 2 and 6.
* Control height differs by page: Store buttons 24 high, Developer buttons 30 high, with 4 px gaps between Store buttons ("Switch off Main catalog" ends at x 249.1, "Remove Main catalog" starts at 253.1).
* Groups are separated by lines and small gaps (Developer "rect ... 1 high" dividers), not by space (principle 6 says space first).

### 7. Controls at least a finger high, targets never overlap, no cut text

* `size.rs:21-23`: `MIN_TOUCH = 44`, `MIN_POINTER = 24`. The Store golden buttons are 24 high, the pointer minimum, below the 44 touch minimum the shared size rules define for a finger.
* Store golden: "Trusted key: Acme Labs (ab12cd34ef56ab12…)" and the fingerprint line are cut with an ellipsis, so the full key cannot be compared.
* Store golden: "A store added by address is read first: you compare its key's fingerprint with the one its owner gave you, ..." is split across two lines by hand, and its second line starts with "and only then ...": the sentence is cut by the layout, not the meaning.
* Bluetooth (`bluetooth.rs`): the scan list is cut to a few devices behind "Show {} more devices" with no count by kind, so a phone can be hidden; "Stop scanning ({s} s)" puts a countdown into the button label (principles 7 and 8).
* Firewall rows and storage rows have no measured golden; the risk is the same `fit()` ellipsis.

### 8. Empty and error states say what to do next, with one button

* Good: "Cannot read the Waiting settings from the core. This does not mean there are none: press Retry." (assistant), "Cannot read the monitors from the core ..." (displays) is the same pattern with internal words ("the core did not serve this"); see the backlog.
* Bad: "DOCTOR has not run yet" (checkups) with no button. "The official store is coming soon: its address has not been published yet." (store) next to the live button "Add the official IYAKKI store" (golden). "Not available yet" (store) with no reason.
* Bad: "Add the key in Settings → Vault first." (agents), a pointer where the button is missing.
* Bad: "LOCKED: sign in with your password, or press u to unlock it here (or R to start a fresh one)." (vault) names two keys and does not offer the button.

### 9. Dangerous actions apart, and they ask

* Store golden: "Remove Main catalog" (red) sits 4 px from "Switch off Main catalog", and no confirm is visible in the frame.
* Developer golden: "Allow restarts from this computer without asking ... Tap to stop." and "TRUSTED DEV COMPUTER (until you switch it off): for dev and test machines only. Every approval this computer would raise is answered yes by itself and logged ... Tap to switch off." The red line is a one-tap switch that turns every approval into "yes". The owner's rule is one tap to enable, audited (memory: dev machine all approvals); the wording still needs a confirm sentence before it is switched on, and the line sits among ordinary rows.
* Store golden: "Repair, reset or remove the private store" is one button for three actions of different danger.
* Updates (`updates.rs`): "Erase /dev/{} and use it for IYAKKI data?" is a confirm with a device path; it is asked (good), but the path is what the person does not read.

### 10. Search finds a page by what the person would type

* Appearance keywords (`crates/iyakki-app-settings-look/src/lib.rs:31`) include internal words: "sdk", "cli", "runlog", "linuxwin", "k8s", "tales", "dash", "mesh", "rag", "inbox", "lab", "flows". A search for "sdk" lands on Appearance; a search for "widget" lands on Desktop widgets only if the word is in the keyword list.
* The area headings are not the words a person types: "Netservices", "Sound keys", "Firewall shares" are the area ids pretty-printed. The page title "Gemini voice (experimental)" (`voice` `TITLES`) carries the status in the title, not in a chip.
* The assistant's `settings_search` answer (`lib.rs` `run_tool`) is built as "id (title, area)" and the area is the internal id pretty-printed: an id and an internal area name in a sentence to the person.

## Left list: current and proposed grouping

Current (SDK host): 16 area headings, one per crate (`pretty(area)`): Account, Data, People, System, Models, Voice, Agents, Browser, Network, Netservices, Firewall shares, Screen, Look, Sound keys, Developer, Cluster. 76 declared pages. Headings are internal names; no page count is shown.

Proposed: 8 groups, at most 7 pages visible per group, the rest under one "More" row. Counts are the declared pages in each group.

| # | Group (heading) | Pages (in this order; the first 7 are visible) | Hidden under "More" | Count |
|---|---|---|---|---|
| 1 | Start | Overview, Check-ups, Last session log | none | 3 |
| 2 | Account and people | Account, Vault, Vault state, Encrypted home, Secret providers, Cloud access, Cloud mode | Notifications, Matrix account, Announce this device | 10 |
| 3 | This computer and storage | This computer, Time, Power, Battery, Startup, Storage, System update | Memory, Radio, Backup, Install to disk, Setup steps, Kept app data | 13 |
| 4 | Look and screen | Appearance, Desktop widgets, Home layout, Display, Displays, Screensaver, Views | Accessibility | 8 |
| 5 | Sound and devices | Sound, Bluetooth, Keyboard, System sounds | none | 4 |
| 6 | Network and sharing | Network, Link, Share internet, Firewall, Shares, VPN, Domains | SSH tunnels, Remote access, Connect, Machines, SFTP, Client mode | 13 |
| 7 | Apps and AI | Models, Agents, Assistant, Voice, Browser, Skills, Model router | Model host, Model options, Lemonade, Gemini, RAG, RAG order, Wake phrase, Gemini voice, Alexa, Host access, Apps access, App events | 19 |
| 8 | Developer | Developer mode, USB-C, Git keys, Developer cluster, Fleet, Registry | none | 6 |

Notes:
* Group 7 is the one that does not fit 7 visible pages; the "More" row is the honest answer until the app pages are split by an owner decision. The search finds the hidden ones by their words.
* "Store settings" is not a Settings page: it is the Settings tab of the Store app. It stays in the Store and gets a link from group 7 ("Store" as one row, opening the Store app).
* "Radio" sits in group 3 because its page is in the System area; move it if the owner prefers.
* Group names are plain words. The area ids no longer appear as headings; they stay as the internal `AREA` constants.

## Three shared-layout changes with the largest effect

1. **One row and one section drawer for every page** (`crates/iyakki-settings-panel` gets the row; `iyakki-ui-sdk/src/formrows.rs` already has the controls with `with_help`). Today eight area crates carry a `kit.rs` copy (six versions) and several have their own `draw.rs` row helpers, and only 4 areas use `FormRows`. Move the row to the panel crate: label (15 bold), one helper line (13 regular, muted, at most 90 characters, wraps only if the owner allows), one control at the right, same column on every page. Sections use one heading style. Effect: every fix in principles 2, 3, 5 and 9 lands once. Size: L.
2. **Left list: 8 groups, 7 visible pages each, a "More" row, and a page count** (`crates/iyakki-app-settings/src/lib.rs` `rebuild()` and `registry.rs`; `crates/iyakki-ui-sdk/src/treeview.rs` gets the cap). The tree stops using `area_label(area)` for headings; it uses the group in the table above. The same change removes "classic Settings" from the list (`lib.rs:175`) and sets the hint line (`lib.rs:33`). Effect: principles 1, 4, 10 and the first thing the person sees. Size: M.
3. **Type, spacing and targets in one token file** (`crates/iyakki-ui-sdk/src/size.rs` and `tokens.rs`). Add the 24 step to the spacing scale (`SPACE_BASE` becomes 4, 8, 16, 24 with the old steps kept for other apps). Set the pointer minimum for Settings controls to 44 (or use `control_h()` everywhere a control is drawn in Settings), so the 24-high buttons go. Make `fit()` wrap helper lines instead of cutting them with an ellipsis (`canvas.rs:273`) for full-text fields. Give the type roles their four jobs: title 20 bold, section 17 bold, row 15 bold, helper 13 regular. Effect: principles 2, 6, 7 on every app that uses the SDK, not only Settings. Size: M, but it changes the look of other apps, so the gate must rerun their goldens.

## Twenty prioritised fixes

Size: S (a few strings), M (one component or one page section), L (a restructure). "Shared" means the fix is made once in the shared layout (one of the three changes above) and every page gets it; "Page" means the fix is in one crate.

| # | Fix | Page or area | Size | File (crate) | Shared? |
|---|---|---|---|---|---|
| 1 | Replace the 16 area headings with the 8 groups of the table above | Left list | M | `iyakki-app-settings/src/lib.rs` `rebuild()`, `registry.rs` | Yes (change 2) |
| 2 | Cap at 7 visible pages per group, with a "More" row and a count of pages | Left list | M | `iyakki-ui-sdk/src/treeview.rs`, `iyakki-app-settings/src/lib.rs` | Yes (change 2) |
| 3 | Drop "classic Settings" from the list and the page ("opens in the classic Settings", "Open in the classic Settings"): the page says what is wrong, not where the old screen is | Left list, all pages without a panel | S | `iyakki-app-settings/src/lib.rs:175, 513, 517` | Yes (change 2) |
| 4 | Plain hint line: "Type to find a setting. Press Enter to open it." instead of "Esc back · type to search · Enter opens a page" | Host | S | `iyakki-app-settings/src/lib.rs:33` | Yes (change 2) |
| 5 | One row component for all 16 areas; delete the per-area `kit.rs` copies and `draw.rs` rows | All pages | L | `iyakki-settings-panel` (new row), 16 area crates | Yes (change 1) |
| 6 | Spacing 4/8/16/24, control height from one value; the Store golden buttons (24 high) become the Developer ones (30) and then 44 for touch | All pages | M | `iyakki-ui-sdk/src/tokens.rs:67`, `size.rs:23` | Yes (change 3) |
| 7 | Helper lines wrap instead of an ellipsis; fingerprints shown in full on their own line | All pages with helper text | M | `iyakki-ui-sdk/src/canvas.rs:273` (`fit`), `settings.rs` (Store fingerprint) | Yes (change 3) |
| 8 | Developer page: split into five sections (Summary, Pairing, What a computer may do, Restarts, Network and firewall); one row per switch | Developer mode | L | `iyakki-app-settings-developer/src/developer.rs` | No (uses change 1) |
| 9 | Developer: "[x] debug look at the screen and logs" becomes a checkbox row labelled "Look at the screen and logs"; the same for the other scopes | Developer mode | S | `developer.rs` (`FormRow::check`) | No |
| 10 | Developer: remove the tap instructions and key letters ("tap to change (h)", "tap to stop", "Tap to allow", "(tap: none, reading only, all)") | Developer mode | S | `developer.rs` | No |
| 11 | Trusted dev computer: a confirm sentence before it is switched on ("Every approval this computer would raise is answered yes. Turn it on?") and the red line moved out of the list. Owner decision: one tap is the rule; the change is the confirm, not the tap | Developer mode | M | `developer.rs`; behaviour in `iyakki-agent/src/devmode/trusted.rs` | No (owner decision) |
| 12 | Appearance: say "The bell, what needs you, Settings, your account and power always stay." once, not five times | Appearance, Top bar | S | `iyakki-app-settings-look/src/appearance.rs` | No |
| 13 | Appearance: names for the new screens in words ("Editor (new screens, experimental)", "Terminal", "Calendar", "Radio", "Runs", "Chat", "Runs full timeline"); drop "UI SDK" and "version" from the labels | Appearance | S | `appearance.rs` | No |
| 14 | Appearance: one case for option values ("Tight, normal, loose" as in "Default, Compact, Classic") and one control form (radio row) | Appearance | S | `appearance.rs` | No |
| 15 | Store: "The official store is coming soon" must be the row's state (greyed, one sentence with the reason), not a live button "Add the official IYAKKI store" next to it | Store, Settings tab | S | `crates/iyakki-app-store/src/settings.rs` | No |
| 16 | Store: "Remove" for a catalog is apart from "Switch off" (16 px), and asks before it removes; the three uppercase group labels become ordinary section headings | Store, Settings tab | S | `settings.rs` | No |
| 17 | Check-ups: "DOCTOR has not run yet" becomes "The check-up has not run yet" with one button "Run the check-up"; "Last DOCTOR run" becomes "Last check-up" | Check-ups | S | `iyakki-app-settings-system/src/checkups.rs` | No |
| 18 | Vault: "LOCKED: sign in with your password, or press u to unlock it here (or R to start a fresh one)" becomes "The vault is locked. Unlock it to see your secrets." with one button "Unlock my vault" | Vault | S | `iyakki-app-settings-account/src/vault.rs` | No |
| 19 | Bluetooth: remove "done on this page: open Bluetooth and press the key there" and "waits for the person on this page"; "Choose a paired device first (Up/Down)." becomes "Choose a device first." | Bluetooth | S | `iyakki-app-settings-network/src/bluetooth.rs` | No |
| 20 | Agents: the pointer "Add the key in Settings → Vault first." becomes the button "Open the Vault page" (the string exists in the same crate) | Agents | S | `iyakki-app-settings-agents/src/agents.rs` | No |

Backlog, not in the top 20 (same kinds of fix): displays ("Cannot read the monitors from the core: the core did not serve this"), desktop widgets ("Changing the widgets asks the person, so the core's own tool of the same name does it."; "Take my yes back"), appearance search words (`look/src/lib.rs:31`), updates ("system_url (store)", "WRONG signature", "/dev/{}" in the erase prompt), firewall shares ("press s to start it", `shares.rs:359`), Assistant words ("Waiting", "Stall limits", "bundle"), Account "Stored `{name}`." (backticks shown), and the key-letter hints found on every page ("Up/Down", "press u", "R", "e", "m", "k").

## Checks before any fix lands

* Every fix in the top 20 needs a test that reads the new string (TDD rule). The goldens of the four pages above change and must be rewritten once, through rcargo, not by hand.
* Change 3 changes the look of other SDK apps (spacing and targets). Run their goldens before merging.
* The classic Settings copies (`crates/iyakki-apps/src/apps/settings_*.rs`) keep the old strings; do not spend time there.
* Owner decisions needed: the trusted-dev confirm (fix 11), the group names (table above), and the 76 versus 92 page count (the classic list counts 92).

## Limits of this audit

* Pages with no golden (Overview, Account, Vault, Models, Agents, Network, Bluetooth, Display, Sound, Firewall, Storage, System update, Check-ups, Desktop widgets) are audited from source strings. A screen check on a real machine (1920x1080 Pi 5, 2560x1600 Lenovo) is still needed before any size is final.
* The Store page's golden is the Store app's Settings tab, not the Settings host. It is included because the owner named Store settings.
* The audit counts the declared pages, not the pages a cloud or non-admin account sees (`Gate`).
