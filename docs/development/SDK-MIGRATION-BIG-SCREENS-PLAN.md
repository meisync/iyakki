# Moving the two big native screens (Chat and Settings) onto the UI SDK: sizes, pieces, lanes, order

Written 2026-11-27, read-only analysis of the tree on branch `release/alpha.11` (nothing built, nothing run). Owner decision 2026-11-26: every app moves onto the UI SDK (`iyakki-ui-sdk`: `UiApp`, `Canvas`, ports, embeddable views). Done: USAGE, CALENDAR, FIREWALL, RADIO, and the small browser-tile versions of RUNS and CHAT. Method per app: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). Findings of the earlier ones: [SDK-MIGRATION-CHAT-NOTES.md](SDK-MIGRATION-CHAT-NOTES.md), [SDK-MIGRATION-RADIO-NOTES.md](SDK-MIGRATION-RADIO-NOTES.md). Background: [UI-SDK.md](UI-SDK.md), [UI-SDK-DESIGN.md](UI-SDK-DESIGN.md).

Every line count below is `wc -l`, every test count is `grep -c '#\[test\]'` on the files named. Effort numbers (section 6) are estimates and say how they were made.

## 0. What exists today, measured

| Thing | Lines | Tests | Note |
|---|---|---|---|
| SDK widgets file `iyakki-ui-sdk/src/widgets.rs` | 137 | in `tests.rs` | `surface`, `panel`, `button`, `row`, `field` (one text field), `wallpaper_picker`, `series_color` only |
| SDK embeddable views: `ChatView` 605, `ListView` 560 (+`list.rs` 688), `TreeView` 365, `FilesView` 528, `EditorView` 462, plus Terminal, Audio, Media, Camera, Browser, Barcode | about 3 300 for the five named | ChatView 11, ListView 10 | `ChatView` draws plain text |
| SDK `UiKey` | 10 keys, no modifiers | | `Char, Enter, Backspace, Delete, Esc, Tab, Up, Down, Left, Right`; no Ctrl, no F-keys, no Page keys |
| SDK `Canvas` | | | has `gradient`, `clipped`, `image`, `path`; no icon set, no scroll container |
| Old `iyakki-uikit` (the pixel toolkit the native screens draw with) | 21 649 | | `widgets.rs` 823 (the modal `Form`, `Picker`, `render_confirm`), `multiline.rs` 629, `mdtext.rs` 600, `scrolleng.rs` 260, `ctxmenu.rs` 336, `filepicker.rs` 1 153, `controls.rs` 244 (`Slider`), `gfx.rs` 2 435 with 41 `Icon` variants |
| Migrated app crates (new / old tile, code+tests) | CHAT 2 315 / 982, RADIO 2 923 / 1 474, CALENDAR 2 223 / 968, USAGE 1 098 / 400, FIREWALL 723 / 350 | | new is about 2.0 to 2.8 times the old tile; each was about one session |
| `iyakki_shared::sdkapps::IDS` | 74 | | six ids: `edit, cli, calendar, radio, runs, chat`; the same list is spelled out in two test messages (`sdkapps.rs` line 66, `sdk_apps.rs` line 590) |
| `apps/sdk_apps.rs` (the shell's SDK tiles, one `match` arm per id at about line 424) | 703 | | hot file |
| FEATURES.md highest SDK row | F-SDK-313 | | `docs/development/partial-ceiling.txt` is 1457; every new partial row needs a line in `partial-ceiling-raises.txt` |

Important: the SDK `chat` app (`iyakki-app-chat`, 812 + 844 test lines) is the browser tile's scope. It is NOT the native screen. The shell can already show it "as the person's choice" (`display_sdk_apps_set`), but it cannot limit tools or send files (see CHAT-NOTES, "What the shell port cannot do yet"). The plan below grows that same `chat` id into the real screen; no second id.

## 1. CHAT: the real pieces

The native CHAT is `crates/iyakki-apps/src/apps/chat.rs` (5 832 lines: about 3 640 code, 2 190 inline tests, 62 tests) plus these files. Many `chat_*.rs` are NOT screen code: they are agent tools for Settings pages and stay as they are (section 1.3).

### 1.1 Screen pieces (what has to move)

Line ranges of `chat.rs` are of the code section (lines 1 to 3 641); test names from the inline tests. "Port" = what it asks the core through `AppCx` (`cx.`) or the `ChatPort` trait (`chat_port.rs`, 679 lines, 12 `cx.`-style calls; the fake is `FakeChatPort`).

| # | Piece | Files and lines | Reads from the core | SDK today | Missing | Old tests |
|---|---|---|---|---|---|---|
| K1 | Transcript: markdown, tool-block timeline, copy, text selection, links, pictures (SVG, data URLs, base64) | `iyakki-chatview/src/chat_view.rs` 2 348, `chatpic.rs` 617 (+`pixmap.rs` 65), `chat_links.rs` 393 (+tests 486), `chat_select_tests.rs` 216, `chat_pic_tests.rs` 434, `chatpic.rs` in apps 64 | messages from the session; picture files under the person's data dir; link opening only through the person's click | `ChatView` (605): transcript lines, approval card, plain text | rich text block, selection, context menu, inline images, link card, scroll bar (F-SDK-311) | 14 + 5 (chatview crate), 16 links, 7 select, 15 pic, chat.rs tests 9, 14, 15 = 66 |
| K2 | Composer: multi-line box (3 lines empty, grows, scrolls), files dropped on the window, picture from clipboard history, prefill, Send/Stop, chips under the box | `chat.rs` about lines 324 to 350, 508 to 520, 2506 to 2525 and part of `draw` (3 037 to 3 626, shared with K10); uikit `multiline.rs` 629; `chat_box_tests.rs` 197 | `cx.data_dir`, clipboard history, `cx.settings` | `ChatView` message line (one line) | multi-line input widget with caret, wrap, growth, selection (about 700) | box 4 + chat.rs 1, 2, 7 = 8 |
| K3 | Approvals: three modes (Ask first, Auto-approve safe, Autopilot), the live chip while a run goes, amber question blocks with answer buttons, allow for this session, autopilot plan | `chat.rs` 620 to 870 (about 250), `decide` 1 281; `chat_approval_tests.rs` 256, `chat_ask_tests.rs` 270, `chat_live_mode_tests.rs` 183 | `cx.audit`, `cx.settings`, `cx.session`, pinned file under data dir (`write_pin`) | `ChatView` approval card (Allow/Deny, y/n) | mode chip with cycle, yes/no/choice buttons under an answer, chip widget | 6 + 9 + 4 + chat.rs 16, 31, 33, 35, 37, 39, 40 = 26 |
| K4 | Agent runs and jobs: start run, poll, stream steps, budget, stop, wake of pending work, jobs strip and log | `chat.rs` 876 to 1 300 (about 425), `send` and `poll` 1 953 to 2 140 (about 190), `jobs_ui.rs` 60; `chat_assist_tests.rs` 395, `chat_chain_tests.rs` 142, `chat_fake_tests.rs` 112, `chat_router_tests.rs` 67, `chat_fleet_tests.rs` 65, `chat_wake_tests.rs` 68, `chat_m66_tests.rs` 29, `chat_port_tests.rs` 195 | `cx.session` (31 uses in chat.rs), `cx.sessions` 12, `cx.agent` 7, `cx.services` 5, `cx.runs` 5, `cx.tasks_facet`, `cx.audit` 19, `cx.core` | `AssistantPort` (`CoreAssistantPort`), `RunsPort`, `ChatDeskPort` | a wider port (tools mode and files in `SessionConfig`, F-SDK-311/313), a refresh interval owned by the host | 11 + 5 + 9 + 2 + 2 + 3 + 1 + 11 + chat.rs 17, 18, 32, 38, 41, 42, 43 = 62 |
| K5 | Chats list and sessions: side list, switch, delete with its files, older messages load on scroll, resume, FLOWS link and sticky chip, flow form (`ask_form`) | `chat.rs` 1 591 to 1 770 and 587 to 604 (about 200), `chat_form.rs` 147, `chat_resume.rs` 40; `chat_form_tests.rs` 283, `chat_resume_tests.rs` 52 | `cx.sessions`, `cx.session_workdir`, `cx.flows_facet`, `cx.inbox` | `ListView` (done in the SDK chat for "Earlier"), `ChatDeskPort::open_run` | modal form (for `ask_form`), delete confirm dialog | 7 + 1 + chat.rs 10, 11, 12, 13, 44, 45 = 14 |
| K6 | Voice: record, speech to text, wording fix, read aloud with the lit sentence and word, click a sentence to read from there | `chat.rs` 1 294 to 1 560 (about 270), `chat_live_read_tests.rs` 98 (ignored, needs a model) | `ChatPort::transcribe_samples`, `fix_wording`, `reading_synth`, `host_tts`, `HostVoice`, `cx.vault` for engine keys | `AudioView` (plays); nothing records | microphone capture in the SDK (a port and a button state), highlight spans inside rich text | chat.rs 19 to 30 = 12 |
| K7 | Embedded editor split view: open file, selection as marked data, proposals as reviewable edits, unsaved-change guard | `chat.rs` 1 770 to 1 870 (about 100); `edit.rs` 3 364 (the `EditApp` it embeds); `session_tests` and `edit_mode_tests` in `chat.rs` | file system through the policy; `cx.audit` | `EditorView` 462, `iyakki-app-edit` | split layout (two panes with focus), nothing else new | chat.rs 46 to 55 = 10 |
| K8 | Secrets and consent: a credential typed into the chat is held back and goes to the vault; the agent's secret request opens the private form; browser consent | `chat.rs` 2 558 to 2 645 (about 90); uikit `Form`/`secret_form` | `cx.secret_requests` 4, `cx.browser_consent` 4, `cx.vault` 3 | none | modal form with masked field (about 900, shared with Settings) | chat.rs 56, 57, 58 = 3 |
| K9 | Model picker, external coding agents, workspace footer | `iyakki-chatview/src/model_picker.rs` 715, `chat.rs` 2 645 to 2 727, `chat_ext.rs` 194 (+tests 641), `chat.rs` footer functions 790 to 803 | `cx.settings`, `cx.agent`, `extagent_facet` | `ChatView` Model/Role buttons | select/dropdown (about 500, shared) | 3 + 16 + chat.rs 3 to 6, 8 = 24 |
| K10 | Layout: nav, header, chips row, footers, per-size layouts, touch bar state, F-keys, window-mode, drop target | `chat.rs` 2 140 to 2 380 (`App` impl), 2 727 to 3 037 (`draw_nav`, `handle_chat`), `draw` 3 037 to 3 626 | none of its own | `UiApp` + layout helpers | scroll area, size classes (exist), hover | in the other pieces |
| K11 | Core side (parallel, no screen): the `chat` door for the WASM tile and the browser tile host | F-SDK-312 | `iyakki-sdk-tile`, `webservice/tiles.rs`, `appcaps.rs` | | | |

Totals of the screen pieces (code files `chat.rs`, `chat_form.rs`, `chat_links.rs`, `chat_ext.rs`, `chat_resume.rs`, `chat_port.rs`, `iyakki-chatview` 3 750, `jobs_ui.rs`): about 10 900 lines, plus the screen test files about 4 130 lines: about 15 000 lines, about 213 tests (chat.rs 62, screen test files 129, chatview crate 22).

### 1.2 Chat order and dependencies

| Step | Piece | Needs | Can run with |
|---|---|---|---|
| 0 | Skeleton in `iyakki-app-chat`: split `lib.rs` (812) into one module file per piece, add the piece traits as separate files (`chatdesk_<piece>.rs`) so lanes never edit one file | merge owner | wave 1 |
| 1a | K3 approvals + K4 runs and jobs (one lane: they share the run state machine) | chip widget, wider port | K1 if K1 uses the shared rich-text widget |
| 1b | K1 transcript (rich text, selection, links, pictures) | wave 1 rich text, context menu, scroll area, images | K3/K4 |
| 1c | K2 composer | wave 1 multi-line input | everything |
| 2a | K5 chats list + K8 secrets + K9 model picker | wave 1 modal form, select | K6/K7 |
| 2b | K6 voice + K7 editor split | microphone port (new), K1 for the lit words | K5 |
| 3 | K10 layout and integration, parity list, pictures at 360x740 / 800x480 / 1280x720, delete old screen from the default only after the owner agrees | all | |

### 1.3 Not migrated: the chat tools and the port seam

| Files | Lines | What they are |
|---|---|---|
| `chat_appevents.rs` 300, `chat_browser_data.rs` 766, `chat_camvision.rs` 80, `chat_embedbrowser.rs` 87, `chat_embedcameras.rs` 90, `chat_embedmedia.rs` 87, `chat_hostname.rs` 201, `chat_monitor.rs` 64, `chat_resume.rs` 40, `chat_settings.rs` 901, `chat_settings_assistant.rs` 201, `chat_themes.rs` 688, `chat_toolscore_reqs.rs` 141 | 3 646 | agent tools behind `cx.core` / `cx.shared` / `cx.data_dir`; no screen; they keep working unchanged and stay under the chat-reachability gate |
| their tests: `chat_settings_tests` 385 (11), `chat_monitor_tests` 92 (4), `chat_reachability_tests` 104 (3), `chat_browser_downloads_tests` 85 (2), `chat_toolscore_tests` 586 (3, ignored), chat_themes 9, chat_browser_data 8, chat_appevents 4, chat_hostname 4 | | stay |
| `chat_port.rs` 679, `chat_sdk.rs` 139 | 818 | the seam; `chat_sdk.rs` (`CoreChatDeskPort`) is the file the K3/K4 lane widens |

## 2. SETTINGS: panels, areas, shared state

### 2.1 What is there (measured)

`crates/iyakki-apps/src/apps/settings*.rs` (including `settings.rs`): 201 files, 62 089 lines, 1 026 tests (by `#[test]` count), plus `bluetooth_page.rs` 1 607 (1 test), `devices.rs` 1 337 (24 tests), `browser_config.rs` 214 and the WASM overview tile `crates/iyakki-tile-settings` (`lib.rs` 752). The frame is `settings.rs` (2 590; `Tab` enum of 56 pages at line 44; `SettingsApp` at line 980, one struct that owns the state of every page), `settings_nav.rs` 380 (search and the left list), `settings_pages.rs` 286 (the registry: three `match` blocks, one row per page). Pages are already half-panels: 30 `*Panel` structs (`FwPanel`, `VpnPanel`, `RemotePanel`, `DevPanel`, `GitPanel`, `UpdPanel`, `BhPanel`, ...) held as fields of `SettingsApp`, a `keywords()` string per page (settings.rs line 171, 82 `Tab::` arms), and per-page port traits with fakes: `settings_system_port.rs` 13 traits (1 022 lines), `settings_device_port.rs` 13 (1 243), `settings_apps_port.rs` 25 (590), `settings_account_port.rs` 6 (442), `settings_network_port.rs` 1, `settings_browser_port.rs` 1. The code of the pages hardly touches the machine directly: in the area files, `std::fs`, `std::process`, `Command::new` or `std::net` appear 0 to 5 times per area.

Deep links: another app asks for a page with the request `("settings", "tab:<name>")`. Measured: 22 source files send such requests; the names used are `firewall` (18 places), `devcluster` 15, `sound` 14, `developer` 11, `time` 9, `network` 9, `shares` 7, `display` 7, `browser` 7, `vault` 6, `updates` 5, `models` 5, `battery` 5 and 20 more names with one to four uses (`wifi`, `bluetooth`, `clusters`, `git`, `vpn`, ...). `settings.rs` line 1738 (`open_item`) handles `tab:`, plus `tab:clusters`, `git:add`, `matrix:add`, `voice`, and the prefixes `modelhost:`, `platform:`, `share:`; `settings_pages.rs` line 277 (`open_tab_item`) is the part a page may call from its port. The deep link is the contract the panels must keep: `tab_for_name(name)` maps a name (and aliases such as `events` for `appevents`) to a page.

### 2.2 The panel contract

Owner direction 2026-11-27: each Settings page is a small isolated panel. A panel is one `UiApp`-shaped unit in an area crate:

| Part | What it is | Today |
|---|---|---|
| `id` | stable name, also the deep-link name and its aliases (`firewall`, `events`) | `Tab::<X>` + `tab_for_name` |
| `title`, `group` | the heading and the area it sits under | `Tab::title`, `Tab::group`, `CATEGORIES` (8 headings) |
| `keywords` | words the search finds it by | `Tab::keywords` (settings.rs 171) |
| `role gate` | who sees it (administrator, cloud mode hides hardware pages) | `tabs` list built from policy and `cloudmode` |
| `port` | one small trait for what the panel asks of the system, plus `Mem<Panel>Port` (in-memory, with an audit list and a refusal switch) | the per-page traits above; 1 per page |
| `event` / `view` / `deferred` | the SDK `UiApp` pair; `deferred()` for the tile | `handle_x` / `render_x` |
| `deep_links` | extra items it answers beyond the name (`git:add`, `matrix:add`, `tab:clusters`) | `open_item` branches |
| `tool_specs` | its chat tools (a read tool, an asking change tool), which today live in `chat_settings.rs`, `chat_themes.rs`, `chat_hostname.rs` and the agent crate and are gated by `chat_reachability_tests` | scattered |
| `tests` | its own tests on its fake port | `settings_<page>_tests.rs` |

A panel owns its state (its `*Panel` struct, its selection, its scroll), takes everything from its port, and names no other panel. A panel that wants another page returns an `Open("tab:<id>")` request to the host, as the Firewall tile does today (`iyakki-tile-firewall/src/lib.rs` line 175).

### 2.3 The thin host app (`iyakki-app-settings`)

| Job | Built from | Old code it replaces |
|---|---|---|
| list the panels grouped by area | `TreeView` (areas as branches, panels as leaves; exists, 365 lines) | `settings_nav.rs` list (380 lines, 6 tests) |
| search over every panel's title and keywords | `ListView` filter (exists, 560 lines), fed with `title + keywords + area` of all panels | `nav_query` and `settings_nav` search |
| show the chosen panel | the panel's `view` inside a `scroll_area` (W1); narrow panes show the list or the page, one at a time (size class) | `narrow`, `show_list` |
| deep links | one function `open(item)`: `tab:<name>` asks the registry; `<area>:<action>` items go to the owning panel's `deep_links` | `open_item` (about 120 lines) and `tab_for_name` |
| role gate and cloud mode | registry filters panels by their gate | the `tabs` list |
| Overview, attention list, "usual places" | one more panel in the system area, reading the other panels' summaries only through a small `Summary` method each (never their state) | `settings_overview.rs` |
| chat tools of the host | `settings_page_open` and the search tool | none or scattered |

The host is about 600 lines of new code plus the registry; it needs no knowledge of a page's keys. Old frame files to port: `settings.rs` 2 590 (most of it page state that moves out), `settings_nav` 380, `settings_pages` 286, `settings_port` 181, `settings_tests` 527 (9 tests), `settings_ia_tests` 412 (11), `settings_responsive_tests` 87 (2).

### 2.4 Areas (15 area crates plus the host)

An area is a crate `iyakki-app-settings-<area>` of a handful of related pages, sharing one `Cargo.toml`, one `lib.rs` with `pub fn panels() -> Vec<Box<dyn SettingsPanel>>`, its ports in `ports.rs` and its tests. Sizes are old lines including tests (from `grep`/`wc -l`; `code` = files not ending `_tests.rs`), and test counts; the per-page shared test files are in 2.6.

| # | Area crate | Pages (panels) | Old files | Old lines | of it code | Tests | Special pages |
|---|---|---|---|---|---|---|---|
| 1 | `-account` | Account, Vault, SecretProviders, EncHome, VaultState | 11 | 1 930 | 1 115 | 33 | Vault and SecretProviders hold masked fields (secrets must not travel as plain events); EncHome is a key flow |
| 2 | `-data` | Backup, Storage, Install, Updates, Wizard | 12 | 3 811 | 1 812 | 62 | Updates (progress, update packs from a folder or stick), Backup (file picker), Storage (block devices) |
| 3 | `-people` | Cloud, CloudRoles, Notifications, Matrix, Announce | 12 | 2 119 | 980 | 42 | CloudRoles (table of people and roles) |
| 4 | `-system` | Overview, Time, Battery, Power, Computer, Startup, SessionLog, Memory, Radio (stations), AI hardware | 23 | 4 856 | 1 970 | 122 | Time (clock-face preview), Overview (reads the others' summaries) |
| 5 | `-models` | Models, ModelHost, ModelOpts, Lemonade, Gemini, Rag, RagOrder, Skills, ModelRouter | 16 | 4 760 | 2 681 | 48 | Lemonade (model list with download progress), ModelHost |
| 6 | `-voice` | Voice, VoiceWake, GeminiVoice, Alexa | 6 | 1 494 | 1 182 | 11 | Voice test sentence and microphone |
| 7 | `-agents` | Agents (with login scan), Assistant, HostAccess, AppAccess, AppEvents | 10 | 3 018 | 1 910 | 29 | Agents (external CLI login scan) |
| 8 | `-browser` | the 16 Browser pages (Block, Headers, Graphics, Media, Protect, Proxy, Short, Sites, Speed, Devices, Bad, Cert, Choices, Dev, ...) | 29 | 3 585 | 1 749 | 69 | none: plain forms; Headers is a table |
| 9 | `-network` | Network (Wi-Fi, Ethernet, MAC mode), Link, Share internet and the hotspot, Bluetooth with tethering | 10 + `bluetooth_page` | 6 093 | 2 920 | 116 | Bluetooth (live state, one pairing at a time, 57 tests in `settings_bt_tests.rs` 1 815 lines), Wi-Fi scan and password forms |
| 10 | `-netservices` | SshTunnels, Vpn, Domains, Remote, Connect, Machines, Sftp | 14 | 3 546 | 1 993 | 43 | Remote and Connect share one `RemotePanel` (23 uses each), so they stay together with Sftp |
| 11 | `-firewall-shares` | Firewall (and the simple view), Shares (shared folders) | 6 | 3 404 | 1 875 | 60 | Firewall (embeds the SDK app `iyakki-app-firewall`, which exists), Shares (folder tree with permissions) |
| 12 | `-screen` | Display, Displays, ScreenSaver, Accessibility | 7 | 1 661 | 991 | 31 | Displays (per monitor) |
| 13 | `-look` | Appearance, HomeLayout, Views, theme and UI-size cards, page scroll | 8 | 1 887 | 1 194 | 24 | Appearance (live preview; `wallpaper_picker` exists) |
| 14 | `-sound-keys` | Sound, SystemSounds, Keyboard | 6 | 2 706 | 1 214 | 46 | Sound (sliders, meters), Keyboard (key capture, 24 tests) |
| 15 | `-developer` | Developer, GitKeys, Usbc | 6 | 3 564 | 1 910 | 38 | Usbc shares `devel` state with Developer (37 uses) |
| 16 | `-cluster` | DevCluster, Fleet | 4 | 2 557 | 1 487 | 19 | DevCluster (many machines, 1 227 lines) |

That is 16 area crates; Account and People can be merged and Look and Screen can be merged if 15 is wanted. Total of the sixteen: 51 700 lines (the other 10 400 are the host, the shared kit and the split of shared files, 2.6).

### 2.5 Pages that share state (must stay in one area), from the code

| Share | Evidence | Rule |
|---|---|---|
| Network, Link, Share internet, MAC mode | `handle_hw` in `settings_hw.rs` (269): on the Network tab, `self.share.open` sends keys to `handle_share`, key `i` opens it; `settings_link.rs` uses `self.wifi` and `self.hw`; `settings_forms_c.rs` uses `self.wifi`; the `WifiEnv` (settings.rs line 917) and `LinkWatch` are one object | area 9, one crate, one `WifiEnv` |
| Bluetooth and tethering | `bluetooth_page.rs`: `RowAct::Tether`, key `t` turns the first phone's tethering on (the phone then becomes the machine's uplink, which the Network page shows); `devices.rs` rows name "tether" and the Wi-Fi adapter; the Overview asks `self.hw.bt_needs_firmware()` | in area 9 with Network; Overview reads it through a summary |
| Network, Display, Sound halves of one pane | `settings_hw.rs` maps `Tab::Network`, `Tab::Display`, `Tab::Sound` to `DevTab::*` of one `DevicesPane` (`self.hw`, 1 337 lines in `devices.rs`); `self.hw` is also used by `settings_display`, `settings_sound`, `settings_storage`, `settings_updates`, `settings_overview`, `settings_link` | `DevicesPane` becomes a small library crate `iyakki-settings-devices` (not a panel): each of areas 9, 12, 14, 2 and 4 makes its own instance. Not proven that two instances are equal to one shared one (it keeps rows read from the machine, a scroll and a selection); the area-9 lane checks this first |
| Remote, Connect, Sftp | `self.remote` is 23 uses in each of `settings_remote.rs` and `settings_connect.rs`; `sftp_lines` in remote | area 10 |
| Developer and Usbc | `self.devel` (83 uses in developer, 37 in usbc) | area 15 |
| Sound and SystemSounds | `sysnd_*` helpers, `hw` | area 14 |
| Two panels both called `SharePanel` | `share_page::SharePanel` (internet sharing) and `shares_page::SharePanel` (shared folders) | different areas (9 and 11), renamed `InternetSharePanel` and `FolderSharesPanel` in wave 0 |
| `settings_system_port.rs` (13 traits), `settings_device_port.rs` (13), `settings_apps_port.rs` (25), `settings_account_port.rs` (6) | one file serves several areas | split by trait into each area's `ports.rs` in wave 0 (mechanical) |

### 2.6 Shared files to split in wave 0

| File | Lines | Tests | Goes to |
|---|---|---|---|
| `settings.rs` | 2 590 | 0 | page state fields move to each area; the rest is the host |
| `settings_forms_a` to `_d` (submit arms of forms) | 775 | 0 | the area of each form |
| `settings_system_port` + `settings_device_port` | 2 265 | 0 | the areas' `ports.rs` |
| `settings_b_fakes_tests` 831, `settings_b_ports_tests` 1 477, `settings_d_fake_tests` 1 356 | 3 664 | 158 | "one module per page", so each module goes to its area |
| `settings_lane_a..d_tests` | 974 | 46 | the area of each test |
| `settings_bluetooth.rs` 36, `settings_pages.rs` 286, `settings_nav.rs` 380, `settings_port.rs` 181, `settings_tests.rs` 527, `ia` 412, `responsive` 87 | 1 909 | 30 | the host |
| `devices.rs` | 1 337 | 24 | `iyakki-settings-devices` |
| Total | about 13 800 | about 258 | |

### 2.7 Which areas can be a WASM tile on their own

Measured: the browser tile host (`iyakki-agent/src/webservice/tiles.rs`) answers these tile doors today: `settings.get`, `settings.set`, `settings.page`, `settings.form` (the overview tile), `wifi`, `system_sounds`, `battery_percent`, `saver_battery`, `theme`, plus `list/read/write` of files, `copy/paste`, `model/decide/approval` of the assistant. Nothing else about the system is reachable. So an area is a tile only after a door exists for each of its ports (`CoreXxx` in `iyakki-sdk-tile/src/ports.rs`, which has nine: Storage, Dock, Terminal, Usage, Wallpaper, Files, Browser, Assistant, Cameras) and a capability in `appcaps.rs`. A tile also cannot start threads: `std::thread` or `mpsc` appear in areas 3 (5 uses), 6 (3), 10 (2), 15 (4), 16 (3) and must become polled port calls (W16).

| Class | Areas | What the tile needs |
|---|---|---|
| T1: only settings and the person's own data behind a door | 3 people, 5 models (3 `std::fs/process` uses to look at), 6 voice, 7 agents, 8 browser, 13 look, 12 screen (Accessibility and Screen saver; Displays need the monitor door), 4 system (battery door exists; Time, Power need doors) | one generic `settings` door with a per-panel namespace, an approval card per change; about 1 to 2 doors per area |
| T2: secrets or files must pass | 1 account (Vault, SecretProviders, EncHome: secrets never through a tile event; the door returns names only), 2 data (Backup and Updates take paths and run root jobs; 5 `fs/process` uses and 9 hardware words) | doors with paths checked by the core; no secrets in tile frames |
| T3: hardware or root | 9 network and Bluetooth (18 hardware words: `devctl`, `device_types`), 10 netservices (12: wireguard, ssh), 11 firewall (nft; `CoreFirewall` does not exist yet, the SDK firewall app uses its own port), 14 sound and keyboard (devices), 15 developer and Usbc, 16 cluster (ssh, kube) | a facet per device kind in the core; these areas stay native first and become tiles last |

The honest answer for the first release: a Settings area is a tile only for T1; T2 and T3 run as native SDK panels in the shell and as tiles when their doors exist.

## 3. The shared-widget lane (wave 1, one agent, built once)

Start from the pilot gaps table in the template (gaps 1 to 10) and add what Chat and Settings need. Sizes are new lines including tests, estimated from the old uikit file that does the same job (shown), because the SDK version is about 1.5 to 2.5 times a tile's size. Each widget is a new module file (never `widgets.rs` itself, which only gets a `pub use` line), with an entry in a page of `dist/sdk/gen-widget-docs.py`.

| # | Widget | Needed by | Old equivalent | Estimate (lines) | Template gap |
|---|---|---|---|---|---|
| W1 | `scroll_area` with scroll bar, wheel, touch drag, follow-focus | all Settings pages, Chat lists | `scrolleng.rs` 260 | 350 | 2 |
| W2 | Hover: shell sends `MouseMove` as `Pointer{Move}`, `displaylist.js` sends `pointermove` without button, region hover flag | Settings rows, Chat links, tooltips | in `Gfx` | 250 (touches 3 host files) | 1 (F-SDK-222) |
| W3 | Modal dialog, confirm, and modal form (fields: text, secret, path, number; Tab, Shift+Tab, Enter, Esc; error line; note) | 54 Settings files, Chat K5/K8 | `widgets.rs` 823 | 900 | new |
| W4 | Form rows: label, help line, error line, switch, checkbox, radio, slider, number stepper, two columns on wide panes | all Settings pages | `controls.rs` 244 + per page code | 450 | 5 |
| W5 | Select / dropdown / picker with search | Settings, Chat model picker | `Picker` in `widgets.rs`, `model_picker.rs` 715 | 500 | new |
| W6 | Tab strip and segmented control | Settings pages (250 uses), Radio/Usage | per page | 200 | 5 |
| W7 | Stat card, badge/chip, progress bar, legend, empty state, section title | Settings Overview, Updates, Models, Chat chips | `card.rs` 181 | 450 | 5 |
| W8 | Icons (41 `Icon` variants in `gfx.rs`) as SDK path icons: `Canvas::icon(name, rect, colour)` | Settings nav, Chat header, buttons | `gfx.rs` | 600 | 3 |
| W9 | Multi-line text input (caret, wrap, grow, scroll, selection, paste) | Chat composer, Settings notes fields | `multiline.rs` 629 | 700 | new |
| W10 | Rich text block: headings, bullets, code, links, bold, selection, copy, lit-word spans | Chat K1, K6, Help text | `mdtext.rs` 600 + `chat_links.rs` 393 | 800 | CHAT-NOTES 2 |
| W11 | Context menu | Chat links and selection | `ctxmenu.rs` 336 | 350 | new |
| W12 | Key modifiers and more keys (Ctrl, Alt, Shift, Page Up/Down, Home/End, F-keys) through shell, `displaylist.js` and the WASM ABI | Chat Ctrl+C/V/P, Settings Keyboard page | `Key` in `ui.rs` | 300 (three hosts) | F-SDK-227 |
| W13 | Table with columns and sort, row actions | CloudRoles, Headers, Firewall rules, Fleet | per page | 350 | new |
| W14 | File path field with picker (a `FilesView` mode) | Backup, Updates, Models, Git keys | `filepicker.rs` 1 153 | 400 | new |
| W15 | Tooltip / toast / status line | Settings, Chat | `tooltip.rs` | 200 | new |
| W16 | Port refresh interval owned by the host (`PortEvent` or a per-port interval) | Chat runs, Bluetooth scan, Updates | | 200 | 8 |
| W17 | Chat-only: inline images (SVG/data/base64 raster cache) | Chat K1 | `chatpic.rs` 617 | 500 | (owned by Chat lane K1, not wave 1) |
| | Total wave 1 (W1 to W16) | | | about 7 200 | |

Two groups: the **minimum set** that unblocks lanes (W1, W2, W3, W4, W6, W7, W8, W12): about 3 500 lines, about 2 sessions; the **rest** (W5, W9, W10, W11, W13 to W16): about 3 700 lines, about 2 sessions, which Chat K1/K2 and Settings S4, S6 and S8 need a little later. If the owner wants wave 1 finished in less time, the second group can go to a second agent on its own module files (no shared file except the `pub use` list and the docs page list, which the merge owner adds).

## 4. Waves, lanes, files each lane owns

### Wave 0 (merge owner plus one splitter, about 3 sessions, before anything starts)

Everything every lane would otherwise touch, in one or two commits:

- Ids: `settings` added to `iyakki_shared::sdkapps::IDS` (7 ids) with the two test messages updated (`sdkapps.rs` line 66, `sdk_apps.rs` line 590); the `settings` arm in `sdk_apps.rs`. Chat gets no new id.
- Empty crates, listed once in the workspace `Cargo.toml`, `iyakki-apps/Cargo.toml`, `dist/scripts/crate-layers.txt`, `iyakki-ui-preview/Cargo.toml` and the SDK "no machine access" test list: `iyakki-app-settings` (host), `iyakki-settings-devices` (library), and the 16 `iyakki-app-settings-<area>` crates, each with `pub fn panels()`.
- The `SettingsPanel` trait (section 2.2), the registry in the host with 16 `extend(...)` lines (one per area, frozen), the `open("tab:<id>")` request type.
- The mechanical split of 2.6 (ports by trait, shared tests by module, forms by page, `SharePanel` renamed). The old screen keeps working from the same code through re-exports until all areas are merged; nothing is deleted.
- The Chat skeleton (section 1.2 step 0), the row ID ranges and the pre-raised ceiling (section 5).

### Wave 1: widgets (section 3), one agent, 4 to 5 sessions; the first 2 sessions release the minimum set. Wave 0 and wave 1 run at the same time (different files).

### Wave 2: lanes in parallel (after the minimum set is merged)

Chat lanes (files they own):

| Lane | Owns | Old lines / tests | Needs |
|---|---|---|---|
| CH-A: K3 + K4 | `iyakki-app-chat/src/{approvals,runs,jobs}.rs`, `iyakki-ui-sdk/src/chatdesk_runs.rs`, `iyakki-apps/src/apps/chat_sdk.rs` | about 3 900 / 88 | W7, W16, W12 |
| CH-B: K1 | `iyakki-app-chat/src/transcript.rs`, `iyakki-ui-sdk/src/{richtext_chat,inlineimage}.rs`, `chatview.rs` | about 4 100 / 66 | W10, W11, W1, W2 |
| CH-C: K2 + K5 + K8 + K9 | `iyakki-app-chat/src/{composer,chats,secrets,models}.rs` | about 4 300 / 49 | W9, W3, W5 |
| CH-D: K6 + K7 | `iyakki-app-chat/src/{voice,editorsplit}.rs`, a microphone port file in `iyakki-ui-sdk` | about 1 000 + editor / 22 | W10, W16 |

Settings lanes = areas. A lane owns its crate `crates/iyakki-app-settings-<area>/**` (its `Cargo.toml`, `lib.rs`, `ports.rs`, tests, golden files) and the old files listed in 2.4 only for reading until the final deletion (which the merge owner does). It does not edit the host, the registry, another area, or any shared file of section 5. "Old files" below are the `settings_<name>.rs` and `_tests`/`_port_tests` files of the pages named; sizes are in 2.4.

| Lane | Crate | Old files it ports (page names; `+` = file stems) | Old lines / tests | Needs from wave 1 |
|---|---|---|---|---|
| S1 | `-network` | network, link, share, hw (Network third), mac, bt, network_port, `bluetooth_page.rs`, `settings_bluetooth.rs`, the Network and Bluetooth modules of `settings_d_fake_tests` | 6 093 / 116 | W3, W4, W7, W16 (also `iyakki-settings-devices` first) |
| S2 | `-developer` | developer, git, usbc | 3 564 / 38 | W3, W4 |
| S3 | `-cluster` | devcluster, fleet | 2 557 / 19 | W13, W16 |
| S4 | `-firewall-shares` | firewall, fwsimple, shares (embeds `iyakki-app-firewall`) | 3 404 / 60 | W3, W13 |
| S5 | `-netservices` | sshtunnels, vpn, domains, remote, connect, machines, sftp | 3 546 / 43 | W3, W4, W13 |
| S6 | `-data` + `-account` | backup, storage, install, updates, wizard, account, vault, vaultstate, secretproviders, enchome | 5 741 / 95 | W3, W4, W14 |
| S7 | `-system` + `-people` | overview, time, battery, power, computer, crashlog, startup, memory, radio, aihw; cloud, cloudroles, notifs, matrix, announce | 6 975 / 164 | W1, W4, W6, W13 |
| S8 | `-models` + `-voice` | models, modelhost, modelopts, lemonade, gemini, rag, ragorder, skills, router, choices; voice, voicewake, geminivoice, alexa | 6 254 / 59 | W3, W4, W5 |
| S9 | `-agents` + `-browser` | agents, assistant, host, appaccess, appevents, apps_port; the 16 browser pages and `browser_port` | 6 603 / 98 | W3, W4, W13 |
| S10 | `-screen` + `-look` + `-sound-keys` | display, displays, screensaver, access; appearance, homelayout, views, cards, pagescroll; sound, sounds, keyboard | 6 254 / 101 | W2, W4, W6, W7 |

That is 4 Chat lanes and 10 Settings lanes (one or two areas each, 5 000 to 7 000 old lines, except S1 6 100 and S7 7 000). The lanes can be cut to one area each (16 lanes) if more agents are free; the area boundaries do not move. Do not run all at once: one build at a time on the AMD host, builds on the Macs; 6 to 8 agents at a time is the practical limit, so S1, S6, S7 and the Chat lanes go first.

### Wave 3: remainder (4 to 6 sessions)

| Item | Owner | Content |
|---|---|---|
| Settings host | one agent | `iyakki-app-settings`: `TreeView` of areas, `ListView` search over all keywords, `open("tab:...")` and the other deep links, role gating, the Overview summary, five sizes, the keyboard walk; ports `settings_nav_tests`, `settings_tests`, `settings_ia_tests`, `settings_responsive_tests` (30 tests) and a test that every `tab:` name used in the tree (the list in 2.1) still opens its page |
| Tiles | tile agent, later | the areas of class T1 as WASM tiles (needs the doors of 2.7); `iyakki-tile-settings` (762 lines) is dropped or becomes the Overview panel's tile |
| Chat integration | CH owner | K10 layout, parity list, pictures at three sizes, F-SDK-312 core door |
| Gate | merge owner | five ratchets, warnings, the rows' real Test numbers, goldens, deleting the old files only with the owner's word |

## 5. Hot spots and how to avoid them

| Shared file | Why every migration touches it | Rule |
|---|---|---|
| `iyakki_shared::sdkapps` (74 lines), `sdk_apps.rs` (703), the id lists spelled in two test messages | each app adds an id and a match arm | done once in wave 0 (only `settings` is new) |
| workspace `Cargo.toml`, `iyakki-apps/Cargo.toml`, `iyakki-shell/Cargo.toml`, `iyakki-ui-preview/Cargo.toml`, `dist/scripts/crate-layers.txt`, `tile_crate_deps.allow`, THIRD_PARTY | each new crate is a line in each | 18 crates pre-created in wave 0; a lane edits only its own `Cargo.toml` |
| host registry (`iyakki-app-settings/src/registry.rs`) and the `SettingsPanel` trait | every area registers its panels | frozen after wave 0: 16 `extend` lines already there; a trait change is a request to the merge owner |
| `iyakki-ui-sdk/src/lib.rs` (module list), `widgets.rs`, `dist/sdk/gen-widget-docs.py` | each widget adds a `mod` and a docs entry | wave 1 only, by its one agent |
| `chatview.rs` (605) | K1, K3, K6 all extend it | owned by CH-B; the others use their own view files and ask for hooks |
| `chatdesk.rs` (278), `ChatDeskPort` | every Chat piece adds methods | each lane adds its trait in its own file; `chat_sdk.rs` is owned by CH-A, one `impl` block per piece |
| old `settings.rs`, `settings_pages.rs`, `settings_port.rs`, `mod.rs` (the `mod settings_*` list) | the old screen | not edited by lanes; only the wave-0 split and the final deletion touch them |
| FEATURES.md (2 007 lines; the F-SDK block is near line 1 460) | each lane adds rows; a validator reads it | each lane writes `docs/development/rows/<lane>.rows`; the merge owner appends them per merge. Row IDs (proposal; F-SDK-314 to F-SDK-399 and 400 up are unused today): widgets 320 to 339; Chat CH-A 340 to 349, CH-B 350 to 359, CH-C 360 to 369, CH-D 370 to 379, Chat integration 380 to 389; Settings host 400 to 409; area lanes 20 numbers each: S1 410 to 429, S2 430 to 449, S3 450 to 469, S4 470 to 489, S5 490 to 509, S6 510 to 529, S7 530 to 549, S8 550 to 569, S9 570 to 589, S10 590 to 609 |
| `docs/development/partial-ceiling.txt` (1457) and `partial-ceiling-raises.txt` | each new partial row raises the number; two merges conflict on it | lanes never touch them; the merge owner raises it once per merge, one line per row in the raises file |
| KNOWN-ISSUES.md, CHAT-REACHABILITY.md and `chat-reachability-exempt.txt`, `dist/autotest/scenarios` | gaps and tools found; the reachability gate (`chat_reachability_tests`) wants a tool per Settings page | a lane lists them in its report; the merge owner writes them. A moved panel keeps its tool names |

One merge owner (one agent, or the person) for the whole programme: reads each lane's report, merges in the order of section 4, runs the five ratchets, keeps the row ranges. A lane that needs a change in another lane's file reports it and works around it in its own file.

## 6. Effort in agent-sessions (a session is 25 to 40 minutes of one Sonnet agent)

How the numbers were made: from the five finished migrations, a session produced a new crate of 0.7k to 2.9k lines (code plus tests; CHAT 2 315, RADIO 2 923, CALENDAR 2 223) for an old tile of 350 to 1 500 lines, so about 2 300 new lines is a session and a tile grows 2.0 to 2.8 times. The Settings pages already sit behind ports with fakes, so I use 1.3 times the old lines (these include tests) for Settings and 1.7 for Chat (its transcript, composer and voice are redrawn, not moved). The ratios are assumptions, not measured on this code; the first finished lane must replace them. Figures include rework after the build and the checks.

| Work | Old lines | New lines (estimate) | Sessions | Range |
|---|---|---|---|---|
| Wave 0 (contract, split, crates, ids, ceiling) | 13 800 moved | 1 500 | 3 | 2 to 4 |
| Wave 1 widgets W1 to W16 | | about 7 200 | 4 | 3 to 6 |
| Chat CH-A (K3 + K4) | 3 900 | 6 500 | 3 | 2 to 4 |
| Chat CH-B (K1) | 4 100 | 7 500 | 3 | 3 to 4 |
| Chat CH-C (K2 + K5 + K8 + K9) | 4 300 | 6 000 | 3 | 2 to 4 |
| Chat CH-D (K6 + K7) | 1 300 | 2 500 | 1 | 1 to 2 |
| Chat integration (K10, parity, pictures, F-SDK-312) | 1 150 | 3 000 | 2 | 2 to 3 |
| **Chat total** (about 15 000 old lines) | | about 25 500 | **12** | 10 to 17 |
| Settings S1 network + Bluetooth | 6 093 | 7 900 | 4 | 3 to 5 |
| Settings S2 developer | 3 564 | 4 600 | 2 | 2 to 3 |
| Settings S3 cluster | 2 557 | 3 300 | 2 | 1 to 3 |
| Settings S4 firewall + shares | 3 404 | 4 400 | 2 | 2 to 3 |
| Settings S5 net services | 3 546 | 4 600 | 2 | 2 to 3 |
| Settings S6 data + account | 5 741 | 7 500 | 3 | 3 to 4 |
| Settings S7 system + people | 6 975 | 9 100 | 4 | 3 to 5 |
| Settings S8 models + voice | 6 254 | 8 100 | 3 | 3 to 4 |
| Settings S9 agents + browser | 6 603 | 8 600 | 3 | 3 to 4 |
| Settings S10 screen + look + sound-keys | 6 254 | 8 100 | 3 | 3 to 4 |
| Settings host (TreeView, search, deep links, Overview, tests) | about 5 300 | 3 000 | 2 | 2 to 3 |
| **Settings total** (about 52 000 old lines in areas, 62 000 with the frame and shared) | | about 65 000 | **30** | 25 to 40 |
| Merge owner in waves 2 and 3 (merges, ratchets, rows, deletions) | | | 6 | 5 to 8 |
| **Whole programme** | | | **about 55** | **45 to 78** |

Elapsed time: with six to eight agents at a time and each lane three to four sessions in series, wave 0 and 1 take about 3 hours, wave 2 about 3 to 5 hours with the slots filled in turn, wave 3 about 2 hours: about 2 working days, not counting the owner's reviews and the hardware checks. The old screens stay the default until the owner agrees; nothing here deletes them.

## 7. Risks

| Risk | Why | What to do |
|---|---|---|
| A lane starts before the modal form, scroll area or form rows exist | 54 Settings files use `Form`; `popup`/`modal` 753 times, `tabs` 250, `scroll` 421 | no Settings lane before W1, W3, W4 are merged (minimum set) |
| Wave-0 split breaks the old screen | the port files, shared tests and `SharePanel` are used by several pages | the split is mechanical and keeps re-exports; the old tests must pass unchanged before any lane starts |
| `DevicesPane` shared by five areas | `self.hw` is one object today (2.5) | `iyakki-settings-devices` is a library; S1 checks that one instance per panel is equal to the shared one before the others copy the pattern |
| Parity of look: the SDK forbids colour literals and numbers of 3.0 or more (USAGE notes), so pixel layouts are redone as size classes | `chat.rs` draw and the Bluetooth page are pixel layouts | accept differences, list them in a parity table per lane, pictures at three sizes |
| Lit words of a read-aloud reply, selection and click-to-read need text positions in a rich block | W10 must return word rectangles | W10 includes it before CH-B and CH-D start; tests chat.rs 26 to 29 |
| The shell port cannot send files or limit tools (CHAT-NOTES) | `SessionConfig` has no such fields | CH-A widens the core facet: one change in `iyakki-core-api`, reported to the merge owner |
| Tests on real hardware: Bluetooth, Wi-Fi, USB-C, displays, keyboard capture | fakes cover logic, not devices | the owner repeats the hardware checks after the lane merges; Test stays below 100 until then |
| Old tests that draw with `Gfx` and read private fields (layout, "nothing overlaps", caret) | not portable one by one | port the behaviour onto `Host` and `record()` as USAGE did; list the rest as "could not be ported and why" |
| Deep links silently lost | 22 files send `tab:<name>`; aliases live in `tab_for_name` | the host's test walks every name in 2.1 and also `git:add`, `matrix:add`, `tab:clusters`, `modelhost:`, `platform:`, `share:` |
| Tiles are a different build | tile doors exist for the overview only; threads do not exist in a tile | area tiles come last (2.7); until then the panels are native SDK panels |
| Disk and build cost | many agents building the shell crate | one build at a time on the AMD host, rest on the Macs; fresh worktree each, `WORKTREE_DIR` set; no lane runs `cargo test -p iyakki-apps` alone (needs `--features testing`) |
| `iyakki-tile-settings` and `iyakki-tile-chat` (old WASM tiles) look like the screens | two more things called Settings and Chat | keep both until the SDK versions run as tiles through the browser tile host |
| Hidden work: chat-reachability gate, FEATURES rows, goldens at three sizes and 3x text per page | earlier migrations spent a build on each | one pass per lane is in the sessions above; a second is in the merge owner's 6 |
