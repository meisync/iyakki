# SDK reference (generated)

These pages are written by `python3 dist/sdk/gen-widget-docs.py` from the public API and the doc comments of `crates/iyakki-ui-sdk/src`. Do not edit them: change the comment in the code and run the script. The test `crates/iyakki-ui-sdk/tests/docs_fresh.rs` fails when they are stale.

| Page | What is in it |
|---|---|
| [Testing: one contract run against the fake and the real port](testing.md) | The conformance harness: one body of test that states a port's contract (what a person sees) and is run against the in-memory fake and the real implementation, so a fake cannot drift from the real thing. |
| [The app, its context and the host](app-and-host.md) | What an app implements (`UiApp`), what it is handed on every call (`UiCx`), the driver (`Host`), input events and the storage port. |
| [Drawing: Canvas, geometry and the display list](drawing.md) | The one drawing trait, the shapes it uses, the recording canvas and the wire format. |
| [Widgets, size classes, tokens and fonts](widgets-and-style.md) | The small widgets, the size classes and metrics, the design tokens, the font roles and the style-literal lint. |
| [Desktop parts: dock, wallpaper, screens, panes](desktop.md) | What the shell gives an app about its place: arrangement, dock port, wallpaper port, status. |
| [ChatView: the assistant in your layout](chat.md) | The assistant as a component, its port, tools, context and the scripted test port. |
| [BrowserView: a web page in your layout](browser.md) | The embedded browser component and its port. |
| [FilesView: the person's files](files.md) | The file browser component and its port. |
| [TerminalView: the command line](terminal.md) | The terminal component and its port. |
| [EditorView: a text editor](editor.md) | The editor component (the engine is `iyakki-edit`, re-used through the SDK). |
| [AI IDE: the Features screen and the Hands-off screen](ide-features.md) | The feature ledger's list, story and DAG (F-IDE-30) and the screen where a person chooses what Hands-off may answer for a workspace (F-IDE-41), each over its own port. |
| [AudioView, MediaView and the media port](media.md) | The sound player component and the media port (video is `MediaView`, planned). |
| [Barcodes: Code 128, EAN-13, UPC-A](barcode.md) | In-house encoders (no table to recall) and a view that draws them as dark bars on light paper. |
| [CameraView: a camera in your layout](camera.md) | The camera component and its port. |
| [PhoneView: messages, calls and allowed numbers](phone.md) | The phone component (D-BT-PHONE-1 and 2) and its port: a card is asked before anything is sent, dialled or changed in the allowed list. |
| [ListView and TreeView: many things one after the other](lists.md) | The list and the tree: a search filter, selection (none, one or many), keys, wheel and a count line; a tree branch with a limit shows its first children and a More (n) row that opens and closes the rest. |
| [ScrollArea: a window onto long content](scroll.md) | A scroll window with a bar, wheel, keys, touch drag and follow-focus, and the canvas that moves what an app draws inside it; the route that sends the wheel and a finger to the region under the pointer, the drag as wheel steps, and the shared harness every app test scrolls with (F-SDK-870). |
| [Touch verification: tap every control](touch.md) | The conformance helper that taps the centre of every hit region of an app's first frame through the real host path with touch metrics, at five sizes and text 1x and 3x. |
| [UsagePort: token usage by model](usage.md) | The usage chart's port, its in-memory fake (also the older tile's `UsageSource`) and the chart arithmetic. |
| [ListView and TreeView: lists and trees with a search filter](lists.md) | A list or a tree of items an app places in its layout, with a search field, selection (none, one, many), keys and the wheel. |
| [FirewallPort: the firewall screen's facts](firewall.md) | The firewall screen's port, its plain facts, the words made of them and the in-memory fake. |
| [HostFilesPort: the computer the window runs on](hostfiles.md) | The Host files app's port (browse, share, copy in, save out), its plain data and the made-up computer for tests. |
| [RemoteFilesPort: SFTP and FTPS servers](remotefiles.md) | The Remote files app's port (saved connections, server identities, folders, the transfer queue), its in-memory server and the sorting and name rules. |
| [ScanPort: the local network scan](scan.md) | The Net scan app's port (networks, the scanner, the new-device watch, adding a found model server), its in-memory network and the machine filters. |
| [DisksPort: drives, mounts and partitions](disks.md) | The Disks app's port (the scan, mounting, ejecting, unlocking, the reviewed partition plan and the typed-name confirmation, as polled jobs), its in-memory machine and the size rules. |
| [PdfPort: PDF files](pdf.md) | The PDF app's port (the files of Downloads, opening under the person's file rules, a password, a page drawn at a scale, a search, a page's text) with polled answers, and its in-memory documents. |
| [RadioPort: internet radio](radio.md) | The radio's port, its in-memory fake and the station and certificate types the radio app shares with the older tile. |
| [RunsPort: the person's runs](runs.md) | The runs screen's port, its plain data and the in-memory fake. |
| [Events: hear what happens, online and offline](events.md) | The events port, the router with its handlers and actions, and the in-memory port. |
| [FormRows: the rows of a settings page](formrows.md) | Switch, check box, radio group, slider and number stepper rows with a label, a help line and an error line, in one or two columns. |
| [Dialog and ModalForm: modal questions and forms](modal.md) | A modal message or confirmation with buttons, and a modal form with text, secret, path, number and choice fields. |
| [Toolbar: buttons that never take the pane](toolbar.md) | A wrapping tool bar that keeps to a height and puts the buttons that do not fit behind a last More button, so every action stays reachable on a phone and at the largest text size. |
| [TabStrip: tabs and a segmented control](tabs.md) | A row of tabs or a segmented control with one label always chosen, keys and taps. |
| [Cards: stat card, badge, chip, progress bar, legend, empty state, section title](cards.md) | Small display parts of a settings or status page: each draws in the rectangle it is given and returns what it used. |
| [Icons: Canvas::icon and the icon set](icons.md) | The 41 older icons and a few small ones as paths, drawn by the default of Canvas::icon on every canvas. |
| [Picker: a select with a search](picker.md) | A select that opens a modal panel with a searchable list, built on ListView and the Dialog backdrop. |
| [MultiLine: a multi-line text input](multiline.md) | Wrapped lines, caret, selection, a box that grows then scrolls, a maximum length with a notice, paste, and Enter or Shift+Enter to send. |
| [Toasts, status line and tooltip](toast.md) | Transient words driven by the heartbeat: a queue of three toasts, one answer line that keeps its room, and a hover tooltip. |
| [RichText: formatted text with links, selection and lit words](richtext.md) | A block of a small Markdown subset (headings, lists, code blocks with a Copy button, bold, italic, inline code, links) wrapped at any width, with word rectangles, selection, copy events and lit words. |
| [ContextMenu: a popup of named items](ctxmenu.md) | A menu opened at a point or by a long press, with disabled and danger items, a keyboard walk, kept inside the area. |
| [JobsView: the Jobs strip of the person's detached jobs](jobs.md) | A strip that lists the person's detached jobs (work that goes on after its window closes), opens a job's log, stops a job through the port and reads the jobs only while it is shown. |
| [Table: columns, sort, selection and row buttons](table.md) | A table with fixed and weighted columns, sortable headers, row selection, buttons on each row and columns that drop by priority on a narrow pane. |
| [PathField: a path field with a file chooser](pathfield.md) | A text field with a Browse button that opens a modal chooser over the SDK's files port (folders, files, parent, new folder). |
