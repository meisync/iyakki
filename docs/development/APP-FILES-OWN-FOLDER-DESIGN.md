# An SDK app keeps its files in its own folder (F-SDK-9904, design 2026-12-03)

Owner decision 2026-12-03: an SDK app keeps its files in its own folder by default and reaches the person's home only with a named permission.

## 1. What exists today

* `iyakki-approot`: the root of an app, `<home>/.data/<app>/` with `photo video audio document download cache settings temp`, size limits, no `..`, no link out (F-SDK-9102).
* `iyakki-agent::approot_files::AppRootFiles`: a `FilesPort` over one root. Read and write side written and tested (every change asks, stays inside the root). **Nothing hands it to an app yet.**
* `iyakki-agent::approot_tile`: a WASM tile gets a read-only WASI door over its root only when its manifest asks `files.approot` and the person holds the grant.
* The SDK apps (EDIT, FILES, CHAT, the sample, REMOTE FILES) are given `CoreFilesPort` (`iyakki-apps/src/apps/sample.rs`): the core `Files` facet for the person's whole home, no app name, so any SDK app sees all of the home.
* Capabilities `files.read` and `files.write` (param: a folder) already exist in `appcaps`; an `Approval` holds them, Settings, Apps and the chat tools `apps_access_list` / `apps_access_revoke` already list and take them back.

## 2. The new default

An SDK app's files port is `AppFilesScope` (`iyakki-agent::app_files_scope`):

* The app's `/` is its own root (`AppRootFiles`). It never sees the home.
* A named permission adds one virtual folder `Home` at the top. `Home/<path>` is the person's home, limited to the folders the person allowed (one folder such as `Documents`, or the whole home). Without a permission the name `Home` does not exist.
* Tree seen with a permission for `Documents` only: `Home` lists `Documents`; `Home/Documents/...` is the real folder; `Home/Music` is refused.

## 3. Asking, showing, revoking

* The app calls `request_home(folder)`. The answer is a question in words, shown by the app as a card: "notes asks to see and change your files in the folder Documents. Every change still asks you first. You can take this back in Settings, Apps." The whole home gets stronger words ("ALL your files").
* The person's yes (`decide`) records the grant once per app and folder (`files.read` + `files.write`, param the folder) through the `HomeGrants` trait and writes an audit line. A second request for a folder already held is refused with "already allowed".
* The grant is looked up on EVERY call, so a revoke in Settings, Apps (existing page and chat tool `apps_access_revoke`) works at once, also for a change that was asked before and answered after.

## 4. What an app sees without the permission

Its own folder only. A path with `..`, a hidden name, a link out, or any `Home/...` path is refused with: "notes keeps its files in its own folder and has no permission for your files. It can ask you to allow a folder of your files." The refusal names the app and what to do. Nothing is listed or leaked about the home.

## 5. Audit

Grant, refusal-by-revoke and every use of the home route (list, read, change asked, change decided) write one line `app.files.home <app> <what> <folder>`. The app's own folder is its own data and is not audited per call (as before for the app roots).

## 6. Chat

Granting is only by the card (a model never says yes for the person, so no chat tool grants). Reading and revoking are already `apps_access_list` and `apps_access_revoke` (CHAT-REACHABILITY, row `AppAccess`). No new tool and no change of the core surface in this step.

## 7. Tests (written first)

`iyakki-agent::app_files_scope::tests`: own folder is `/`; the home is not reachable and the refusal names the app; a request asks and changes nothing until yes; a granted folder is reachable and its neighbours are not; whole-home grant; a revoke takes effect on the next call and on a waiting change; every home use is audited; own-folder writes never touch the home.

## 8. Decisions and what was written next (lane I6, 2026-12-03)

* **EDIT and FILES hold the home as built-in apps and ask once at first use** (decided with a test, `apps::app_files_port::tests::edit_and_files_start_in_their_own_folder_ask_once_and_a_revoke_closes_the_home`). They start in their own folder, show the same card as any change ("files asks to see and change ALL your files ..."), and after the person's yes the home IS their root (`AppFilesScope::built_in_file_app`), so the home-relative paths the shell and the chat tools hand to EDIT stay valid. A no leaves them in their own folder and they ask again at the next opening; the yes is kept once (an approval) and not asked again. A grant for one folder only never makes the home the root (the virtual `Home` folder of section 2 stays).
* Any other SDK app starts with its own folder and a button "Allow my Documents" in its Files view (`FilesPort::home_offer` / `request_home`); a yes opens only that folder.
* **The grant store** is `iyakki_agent::app_home_grants::ApprovalHomeGrants` over the approvals file: installation `sdk/user/<person>/<app>`, capabilities `files.read` + `files.write` with the folder as parameter (no parameter is all of the home). A folder is held only while BOTH are held now; taking either away (Settings, Apps access, or `apps_access_revoke`) closes it at the next call; a time limit ends it; a new yes after a take-away opens only the folder of that yes (the older folders stay closed).
* **Settings** lists the grant in words ("notes: see your files in the folder Documents", "... change ALL your files (every change still asks)") through `iyakki_shared::accessbroker::readable_grant`; Take it away and Time limit work as for an installed app.
* **Where it lives (layer rule, fixed 2026-12-03)**: the scoping, the grants and the audit are in the CORE (`iyakki-agent::appfiles_real` behind six additive methods of the `Files` facet that name the app: `app_list`, `app_read_text`, `app_change`, `app_decide`, `app_files_state`, `app_home_ask`). The UI program holds only the thin client `apps::app_files_port::CoreScopedFiles` and links no agent code. The core decides by app id which apps are the built-in file apps (`BUILT_IN_FILE_APPS`: edit, files).
* **Shell**: `make_edit` and `make_files` use `app_files_port::scoped_files`. A root that cannot be made leaves the app with no files (never the home).
* **Pickers (lane N5, 2026-12-03, F-SDK-9965)**: VOICE and the Settings file chooser no longer hold the home port. VOICE holds an SDK `PickerView` (the chooser the person drives; no path to type): the person chooses and confirms, the core keeps ONE ticket per person and app (`Files::pick_grant`; the path stays in the core), and the app takes the text or bytes ONCE (`pick_take_text` / `pick_take_bytes`). Its chat tool `voice_read_file_open` now opens the chooser and takes no path. The Settings chooser's port (`ChooserFiles`) lists and can make a folder on a card, and can never read, save, rename or delete. SAMPLE is an SDK app like any other: its own folder plus the "Allow my Documents" button (a picker could not give its editor a place to save, so this is stricter than the first decision and simpler). REMOTE FILES keeps `CoreFilesPort` for choosing what an upload sends and where a download lands (it reaches other machines; decided 2026-12-03).
* Not done: a run on a device.
