# Connector app: the file door (folder picker and drop): design (F-SDK-9900)

Status: design written 2026-12-03 (lane DSN). The first slice of the last section, Google Drive, was built on 2026-12-04 (lane gdrive) against a fake Google; the rest is still design. The owner reads this, says go or changes it, then the build starts. The last section, **Google Drive first** (F-SDK-9910), is the same kind of page for the first vendor drive.

## 1. What it is

The connector app (`iyakki-connect`, decided 2026-11-03) is a small program that opens the IYAKKI page in the browser already on the person's computer. It already has one file route: `--share DIR`, one folder of the person's computer, chosen when the program starts, that the page can list and exchange files with. That route is safe today (no links followed, no overwrite without asking, size limit 128 MiB).

The **file door** is the next step: the person picks a folder with a picker in the page, or drops files onto the page, and those files reach the host-files facet of the computer the window runs on. The same consent and audit as the desktop window applies on the IYAKKI side.

## 2. Who can do what

* **The person at the connector.** Only the person at their own computer picks a folder or drops a file. The page cannot pick one by itself.
* **The IYAKKI machine.** Still decides by its own rules (roles, the host-files switch, the audit). The connector does not widen what the account may do.
* **Another page or site.** Cannot reach the door: the page server listens on the loopback address only, with a one-time token per launch, and checks Host and Origin on every request (already built).
* **An administrator.** Can switch the host-files facet off for the machine; the door then refuses in the facet's own words.

## 3. What asks a person

* **Picking a folder:** the picker is the ask for that folder. Nothing is read until the person has picked it.
* **Dropping files:** each drop shows the list of names and sizes and asks once. The answer defaults to no.
* **Sending to the IYAKKI machine:** the page asks, and the machine's own consent card still applies on its side.
* **Replacing a file that exists:** asks, default no (as `--share` does now).
* **Changing to another folder:** asks, and the old folder is let go at once.

## 4. One folder at a time, no background reading

* Only one folder is granted at any time. Picking another one replaces the grant.
* The grant ends when the page closes, when the program stops, or when the person clicks "Let go of this folder".
* **No background reading.** The program does not watch the folder, does not index it, does not list it on start, and does not read a file unless the person has asked for that file. A test counts the file opens the program makes during a session with no clicks: the count must be zero.
* A dropped folder (a tree, not files) is refused in the first build. Only files are accepted.

## 5. What can go wrong, and what stops it

* **A link swapped in for a file during a read.** Every access walks the path from the granted folder's descriptor with no-follow opens (as `--share` already does). A link anywhere in the path is refused.
* **Files of a secret kind inside the folder** (private keys, the key store of the browser, a `.ssh` or `.gnupg` folder). **Stricter choice, my pick:** these are skipped in the listing with one line saying why, and cannot be sent through the door, even if the person picks the folder that holds them. The list is short and fixed: names starting with `id_`, files ending in `.key`, `.pem`, `.p12`, `.kdbx`, and the folders `.ssh`, `.gnupg`. The security section says so, and the list can grow only by a reviewed change.
* **The person picks their whole home folder.** Allowed, with one line: "this folder holds everything inside it" before the grant. No refusal, since the person decided.
* **A huge file.** Refused at 128 MiB (the limit `--share` already has).
* **Half a file after a crash.** Writes go to a temporary file in the target folder and move into place. A leftover temporary file is removed on the next start of the program.
* **A file moved into the door by another program while the page is open.** The listing is refreshed only when the person asks; a stale name fails cleanly with "no such file".
* **Many files at once.** At most 1000 entries in a listing (as now), and a drop of more than 50 files is refused with a sentence.

## 6. The smallest first build

1. **The picker and the grant.** Pick one folder in the page; the grant is held by the program; the listing runs only on the person's click; the grant ends on close. No drop yet.
2. **One file out, one file in, both with the ask.** Through the existing `--share` engine, so the path rules are not written twice.
3. **The drop.** Files only, the list shown, one ask per drop.

Each step begins with a failing test, then the smallest code (TDD rule).

## 7. The tests it needs

* No background reading: a session with no clicks makes zero file opens (counted with a fake file layer).
* Picking a second folder drops the first grant at once: a read after the change is refused.
* A link anywhere in the path is refused; a link swapped in during a read is refused.
* A secret-kind name is skipped in the listing and refused as a send.
* A drop of a folder is refused; a drop of 51 files is refused; a drop of 50 asks once.
* The ask defaults to no: no answer means no write.
* A file over 128 MiB is refused; a half-written file is never visible under its name.
* A request from another origin, or without the launch token, is refused (already covered; re-run).
* Audit: each send and each grant writes one line with names and sizes, never contents.
* Real run: the program on a Linux desktop, a file dropped, the machine's audit line seen. Not needed for step 1.

## 8. Open questions (with my pick)

1. **Should a drop of a whole folder be allowed?** My pick: not in the first build; files only. A folder tree can come later with its own list and a count.
2. **Should the secret-kind list be shown to the person?** My pick: yes, one line in the listing ("some files are never sent: keys and the ssh folder"), so nothing is hidden.
3. **Should a grant last across restarts?** My pick: no. Each start of the program starts with no folder granted.
4. **Is one ask per drop too much?** My pick: no. Drops are rare and the owner said "always asks".
5. **Should the file door also work on a Mac or Windows?** My pick: Linux first, as the program is built for Linux today; the others need their own run.

---

## Google Drive first (F-SDK-9910)

This is the first real vendor drive, so it is written as a short section here. It is parked until the owner does the first step.

**What the owner must create (once, by hand, about 30 minutes):**

1. A Google Cloud project for IYAKKI.
2. An OAuth client of the web-application kind, with the redirect address of the IYAKKI core's callback (the owner gives the address; it is not written in the repository).
3. The narrowest scope: `drive.file` (only files the app creates or the person opens with it). Not the full drive scope, unless the owner decides otherwise.
4. The consent screen with the app's name, and the owner's own account as a test user while the app is in testing mode.
5. The client id and the client secret, given to the vault by the owner. Never in the repository, never in a chat message.

**What the model builds after that:**

* A `PlaceConnector` for Google Drive over Google's public REST API, written in-house (no vendor library).
* The sign-in: the consent page is opened in the Browser tile; the redirect comes back to the core. If Google's device code route is needed on a machine with no browser, that is a second step.
* List, read, write, copy, delete, share link and resumable upload, each behind its own switch with a consent card, as F-SDK-9910 says.

**Where the token is kept:** in the vault only. The core refreshes it. The page and the tile never see it, and the audit line holds names, never tokens.

**What a person sees:**

1. In Files, "Connect Google Drive", with the scopes in plain words ("files this app creates or you open with it").
2. The Browser tile opens Google's own page. The person signs in there, not in IYAKKI.
3. Back in Files: a Google Drive place. Each copy, delete or share asks once, as the rest of Files does.
4. Disconnect removes the token from the vault at once and says so.

**Honest limits:** while the app is in testing mode only the listed test accounts can sign in. A public release needs Google's review of the app. The first build runs against the owner's own account only.


---

## Google Drive: what was decided and built (2026-12-04, lane gdrive, F-SDK-9910)

The owner asked for Google Drive working in the one Files app by the evening of 2026-12-04, registered by the owner (a Desktop-app OAuth client, the Drive API on, the owner's own account as a test user) and run for real at the Lenovo. Everything below was built and tried against a FAKE Google server; no real Google call has been made. The plain-words walk-through for the owner is `docs/development/GOOGLE-DRIVE-SETUP.md`.

**Where it lives.** The network, the OAuth steps and the tokens are the core's (`iyakki-agent`: `gdrive.rs` the Drive v3 client, `gdrive_oauth.rs` PKCE and the loopback listener, `gdrive_door.rs` the dispatch and the audit). The UI program reaches it through ONE additive core call, `Files::cloud_drive(user, app, DriveReq) -> DriveReply` (`iyakki-core-api/src/clouddrive.rs`), served on the UI socket like the other `Files` calls. The Files app sees the drive as one more `PlaceConnector` (`iyakki-apps/src/apps/files_gdrive_port.rs`, a thin client of that call). Only the Files app may use the door (the core refuses any other app name). A second provider is one more `provider` name, not a new facet.

**Sign-in.** Authorization Code with PKCE (S256) against a loopback redirect `http://127.0.0.1:PORT/callback`: Google's device flow cannot carry the Drive scopes. The core picks the port, listens only for the sign-in, checks the `state` (a wrong one gets a 400 and the listener keeps waiting), takes the first right callback once and closes. The sign-in page address is shown on the core's open-address card (`open_address`, F-SDK-3904): the Browser opens it only after the person's Yes. The token request carries the PKCE verifier. Access and refresh token live in the person's vault only (`google-drive-access-token`, `google-drive-refresh-token`); the state file (`<data>/gdrive/<person>/state.json`) holds the switches, the account's name and the access token's end time, never a secret. The core refreshes 60 seconds early and once after a 401; a refresh that Google refuses deletes the tokens and says "Connect Google Drive again". Remove this drive POSTs to the revoke endpoint, then deletes the vault entries.

**The scope (the choice the brief asked to be named).** This design doc said `drive.file` ("only files the app creates or the person opens with it") and not the full drive scope unless the owner decides otherwise. So the default grant is `https://www.googleapis.com/auth/drive.file`. The full `drive` scope is NOT used anywhere. Because `drive.file` cannot see files made elsewhere, there is one more switch, **read only** (default off): the next sign-in then asks for `https://www.googleapis.com/auth/drive.readonly`, and every change is refused in words before any call. Open for the owner: whether a write-everywhere grant (`drive`) is wanted; it would be a third value of the same switch and a new consent card.

**Configuration.** The owner's client id and secret are two personal vault entries by name (`google-drive-client-id`, `google-drive-client-secret`) that the person types on Settings, Account & people, Vault, New. They are never in the repository, never printed, and never put in a chat tool (the assistant can list the names, not set the values). Decision: no new Settings panel was built; the Vault page is the one place that takes secrets. The place appears in the Files strip once both entries exist (or the switch is on, or it is connected). Open: a dedicated Settings page with the two fields and the switches (a nicer first run, not needed for it).

**What the connector does.** List (`files.list`, 100 per page with `nextPageToken`, `fields=` limited, at most 500 names then "more"); read (`alt=media`, or `files.export` for Google Docs, Sheets and Slides to `.docx`, `.xlsx`, `.pptx`, drawings to `.pdf`, shown with that extension and never written back as native); write (one multipart upload up to 4 MB, a resumable session beyond it: 256 KiB multiples, a `308` with `Range` read, a retry after a 5xx or a cut connection asks `bytes */total` and sends the rest); make a folder; delete = move to the Google Drive trash (`trashed=true`, said in the sentence with "30 days", no permanent delete is ever sent); rename or move (`addParents` / `removeParents`) and copy (`files.copy`), which the door serves but the Files app has no button for yet (its Copy and Move go through read and write); a share link (`permissions.create` type `anyone`, role `reader`) only behind its own switch (default off) and its own question card, answered once; the md5 check after a download and after a one-shot upload; the space used ("3 GB of 15 GB used") from `about.get`. Errors are sentences (full drive, too many requests, not there, ended sign-in), never Google's raw reply. A rate limit (403 with a rate reason, or 429) waits 1, 2, 4, 8 seconds and retries; a 5xx retries a call that is safe to repeat.

**What the person sees.** In Files: Google Drive in the strip; its consent card; Allow; the core's address card; Yes; the Browser on Google's page; "Connected as ..." in Files; the account, access, space and share-link lines; buttons Share links and Remove this drive; chat tools `files_list`, `files_read`, `files_delete` (asks), `files_share` (asks), `files_place_allow` (asks, never opens the page by itself), `files_place_switch` (asks), `files_place_remove` (asks). The audit lines (`cloud_drive`) hold the step, a file name and a size, never a token, the secret, the sign-in address or contents.

**Honest limits.** Reads are at most 8 MB a call (the transport's body limit; a bigger file is refused in words, never cut). The md5 of a resumable upload is not checked (the size Google reports is). While the app is in testing mode only listed test users can sign in. Nothing here was run against Google. Other providers (OneDrive, Dropbox, Box, iCloud Drive, WebDAV, Nextcloud) are the new planned row F-SDK-9984.


---

## First slice built: the core door, the queue, the Files place, the tools, the connector engine (2026-12-04, lane file-door, F-SDK-9900)

The owner approved the design on 2026-12-04 with one addition: a copy asks, then WAITS in a queue, and the person can force-start, pause, resume and cancel it. This is what exists now. Everything was run against in-process fakes and temp folders; no browser, no pinned-TLS transport and no real window was used (see "What remains").

**Core side (`iyakki-core-api`: `hostdoor.rs`, `hostdoor_engine.rs`).** ONE additive call `Files::host_door(user, app, DoorReq) -> DoorReply` (default: "this core has no door to the computer of a connected window"), served over the UI socket with argument 0 held to the signed-in account (`served_auth::RULES`), only for the app `files`. The engine `HostDoor` holds, per person, ONE grant: the connector offers a folder with a one-time handle (`HostDoor::offer`, 16 or more letters and digits, never reused, also not by another person); the reply is a card that names the computer and the folder and says what yes allows; nothing is listed before the yes. A new offer lets the old grant go at once (the connector is told with `release`) and cancels what waited on it. Reads and listings go through the connector only when a call asks (a test counts the connector's calls: zero for a session with no requests). Names with `..`, a separator or a control character that the connector returns are dropped and counted; the design's secret kinds (`id_*`, `.key`, `.pem`, `.p12`, `.kdbx`, `.ssh`, `.gnupg`) are skipped in listings, refused for read and write and left out of a copy plan (the card says how many). A file over 8 MB (the core's own upload limit, tighter than `--share`'s 128 MiB) is left out of the plan in words. At most 1000 files per copy and 4 cards waiting.

**The queue.** Reuse note: the Files app's own copy job (`iyakki-app-files::transfer::Job`) and the Host files copy (`HostFilesCore::copy_start`) are single jobs, not queues; there was nothing to reuse, so the door has the one queue (`hostdoor_engine.rs`), states `queued, running, paused, cancelled, done, failed`. `CopyAsk` plans (walks the source side, counts files and bytes) and returns the card: what, how many files, how many bytes, which way, what happens to a name already there; nothing starts. `CopyAnswer` yes enqueues (runs at once when nothing else runs, else waits and says how many are ahead). `Step` (the Files app's tick) does one file per running job. `Pause` (the next waiting copy takes its place), `Resume` (back in the queue, on where it stopped), `Cancel` (what was copied stays, said in words) and `RunNow` (start now even while others run or wait) each write one audit line by names and sizes. DECISION (mine, the design left it open): Run now asks nothing more than the copy's own yes, because the copy was already approved by name and size; the chat tool for it still asks, like every tool that starts a move of data. Open for the owner: whether Run now should show a card when it starts a second copy at the same time.

**Real core (`iyakki-agent`: `hostdoor_real.rs`).** `AgentCore` holds the door; the account must be known to the core; an administrator switches the door off with the marker file `host-door-off` in the data folder (the door then refuses in words, also an offer); the audit goes to the core's log as `host_door` lines. The person's side of a copy is the real home folder through the core's own `Files` rules (hidden names, links, the home only). `AgentCore::hostdoor_offer` is where the connector's transport hands in the folder.

**Connector side (`iyakki-connect/src/door.rs`).** `Door` grants ONE folder (a new grant drops the old at once, each grant has a fresh handle, nothing is read at grant time) and answers the core's JSON requests (`list`, `read`, `exists`, `write`, `mkdir`) over the existing `--share` engine, so the no-follow walk, the atomic write and the 128 MiB cap are written once; a link anywhere in the path, a `..` and a secret-kind name are refused; links are never listed. `Share::mkdir` was added (no link followed, an existing folder is fine). The file-operation counter (`Door::opens`) stays at 0 until a request arrives.

**Files app.** "This computer" is a place (`iyakki_ui_sdk::hostdoor::DoorPlace`) that appears while a folder is offered: the core's card and Allow, then the listing; a direct write, folder, delete or upload is refused in words ("go through the queue"). Copy and Paste here with My files on the other side raise the core's copy card (Yes or No); Move and a paste inside the same place are refused in words. The queue panel shows the newest four copies and, for the chosen one, the buttons that fit its state (Pause, Resume, Run now, Cancel); keys while This computer is open: Tab next copy, p pause, r resume, n run now, x cancel. Chat tools: `hostdoor_offer_status`, `hostdoor_queue` (read), `hostdoor_pause` (no ask: it changes no data), `hostdoor_copy`, `hostdoor_resume`, `hostdoor_cancel`, `hostdoor_run_now` (ask). The shell adapter is `iyakki-apps::apps::files_hostdoor_port` (a thin client of `Files::host_door`).

**What remains for the row (not built).** (1) The real transport: the pinned-TLS client link from `iyakki-connect` to the core that carries `Door::handle` requests and calls `AgentCore::hostdoor_offer` (today the connector object is in-process). (2) The browser side of the connector page: `showDirectoryPicker` where available, else a `webkitdirectory` drop zone, "Let go of this folder" button, the 50-file drop rule, the notice before a whole home folder is granted. (3) A background pump in the core so a copy goes on without the Files app's tick (today a copy advances only while a Files window ticks). (4) The place appears only if a folder is offered when the Files app opens. (5) Drop of files without a folder grant (step 3 of the design). (6) A real browser run and a real window run (nothing was run in a browser).
