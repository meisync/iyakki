# Google Drive in Files: setup, first run and removal

**For:** the owner, at the machine (the Lenovo), with a Google account that is on the test-user list.
**You will get:** a Google Cloud registration (about 20 minutes, once), two vault entries in IYAKKI, a "Google Drive" place in the Files app, and a way to take the access back.
**Two ways:** the sign-in way (sections 1 to 5) and the service account way (section 5b).
**Status (2026-12-04):** everything IYAKKI does is built and was tried against a FAKE Google server only. No real Google call has been made. Your first real run is the first time, so expect to send me an audit line if something fails (see the last section).

IYAKKI never sees your Google password. You sign in on Google's own page, in the Browser. IYAKKI keeps only the sign-in tokens, and only in your vault.

## 1. The Google Cloud registration (once)

Google changes the console's wording now and then. If a name below is not there, look for the one next to it.

1. Open <https://console.cloud.google.com/> and sign in with your own Google account.
2. At the top, press the project picker, then **New project**. Name: `IYAKKI`. Press **Create**, wait a few seconds, and make sure the new project is the chosen one.
3. Menu (three lines, top left), **APIs & Services**, **Library**. Search for **Google Drive API**, open it, press **Enable**.
4. Menu, **APIs & Services**, **OAuth consent screen**. (In the newer console this is **Google Auth Platform**; press **Get started** there.)
   * **App name:** `IYAKKI`. **User support email:** your address. Press **Next**.
   * **Audience:** **External**. Press **Next**. **Contact email:** your address. Agree to the policy, press **Continue**, then **Create**.
5. **Audience** (or the **Test users** block of the consent screen):
   * **Publishing status** must say **Testing**. Do not press "Publish app".
   * **Test users**, **Add users**: type your own Google address, **Save**. Only addresses on this list can sign in while the app is in Testing.
6. **Data Access** (or **Scopes**, then **Add or remove scopes**): add these two, then **Save**.
   * `https://www.googleapis.com/auth/drive.file` (default: only files IYAKKI creates, or you open with it)
   * `https://www.googleapis.com/auth/drive.readonly` (only used if you switch on "read only", to see all your existing files)
   If the list does not offer them, type them in the "Manually add scopes" box.
7. **Clients** (older console: **APIs & Services**, **Credentials**, **Create credentials**, **OAuth client ID**): **Create client**.
   * **Application type: Desktop app.** (Not "Web application": a Desktop app lets the sign-in return to `http://127.0.0.1` on a port IYAKKI picks.)
   * **Name:** `IYAKKI desktop`. Press **Create**.
8. A box shows the **Client ID** (ends in `.apps.googleusercontent.com`) and the **Client secret**. Keep that window open or press **Download JSON**. For a Desktop app the secret is not confidential in Google's sense, but treat it like a password anyway: do not paste it into a chat, a file in the repository or an email.

What access IYAKKI asks for by default: only files IYAKKI itself creates in your Drive, or files you open with it. With that access Files will NOT show the files you made before in Google Drive. If you want to see and copy those, turn on "read only" (section 3): IYAKKI then asks Google for `drive.readonly` and can read but never change anything. IYAKKI never asks for the full `drive` scope.

## 2. Put the two values in IYAKKI

The client id and the secret are configuration. They are never in the repository.

The easy way (F-SDK-9950c): **Settings**, **Account & people**, **Google Drive**. It says whether each value is set (never the value, not even after saving). **Set the two values** opens a masked dialog for the client id and the client secret and keeps both in your own vault; **Change the two values** asks first; **Remove the two values** asks too. The assistant can open the dialog on your screen but never types, sees or receives a value.

The by-hand way (the same result): on the **Vault** page (the "My secrets" list: your personal vault; unlock it with your login password if it says locked):

1. Press **New**. **Name:** `google-drive-client-id`. **Value:** paste the Client ID. Save.
2. Press **New** again. **Name:** `google-drive-client-secret`. **Value:** paste the Client secret. Save.

Then close Settings and open **Files**. A **Google Drive** place now appears in the strip next to **My files** (it is not there until both entries exist).

The assistant can list the names (never the values) but cannot type the values: you type them on the Vault page.

## 3. Connect

1. In Files choose **Google Drive**. It shows a card: what Files may do (list, read, write, copy, move to the trash; nothing else on your account), and that a link anyone can open is made only if you switch it on and say yes each time. Press **Connect**.
2. A second card from the core names the address that will open (`accounts.google.com`). Press **Yes**. The Browser opens Google's own page. (Pressing **No** opens nothing.)
3. On Google's page, pick your account. In Testing mode Google shows **"Google hasn't verified this app"**. That is expected: press **Continue** (in some versions first **Advanced**, then **Go to IYAKKI (unsafe)**). Then Google lists the access asked for; press **Continue** or **Allow**.
4. The Browser page says "Google Drive is connected to IYAKKI. You can close this tab." Go back to Files: within a second or two the place shows your folders and a line "Connected as ...".
5. Under the buttons you see the account, the access held, the space used ("3 GB of 15 GB used") and whether share links are on.

Switches (each also has a chat tool; the assistant asks you first):
* **Share links** button: off by default. When on, **Share** on a file asks a card ("anyone who has the link can read") and makes the link only after Yes.
* **Read only** (`files_place_switch`, `readonly`): takes effect at the next connect. To change it, set the switch, then press **Reconnect** (it asks first, takes the access back and signs in again) or **Disconnect** and connect later.
* **Delete** (chat tool `files_delete`): moves to the Google Drive **trash**, where it stays 30 days. IYAKKI never deletes for good.

**Rename and move** (F-SDK-9950a): pick a file or folder in the drive and press **Rename**, type the new name, Enter; a card asks, and only Yes changes it at Google (one `files.update`, no copy). **Move** then **Paste here** inside the same drive is one change too. A drive connected read only (or a service account without full access) says so in words and asks nothing. The assistant has `files_rename` and `files_move` (they ask first).

**Big downloads** (F-SDK-9950b): a file of any size is read in pieces of at most 4 MB into a local file with a progress bar, checked against Google's md5 at the end, and it goes on where it stopped if it was cut (`files_download`, `files_download_status`). The Download button shows while a folder of the window's computer is offered and accepted (F-SDK-9950e): the file lands there in pieces as `name.part`, gets its name only when whole and never replaces a file; the core asks first and the audit names the file and its size.

**Buttons by state** (F-SDK-9950d): **Connect** shows only while the drive is not connected; while it is, **Disconnect** (revokes, deletes the saved sign-in) and **Reconnect** (asks, then signs in again) show instead. A service account with nothing shared shows a calm sentence ("Share a folder with <the account's email>") instead of a refusal line (F-SDK-9978a).

Copy to and from your own files goes through the normal Files copy (mark, open the other place, Paste here). A big upload goes in pieces and carries on after a cut.

## 4. Remove the access

* In IYAKKI: Files, Google Drive, **Disconnect**. IYAKKI tells Google to revoke the access, deletes the two tokens from your vault, and says so. The two registration entries stay, so you can connect again.
* At Google: <https://myaccount.google.com/permissions>, choose IYAKKI, **Remove access** (also does it if IYAKKI could not reach Google).
* To delete the registration as well: delete the two vault entries and, in the Cloud Console, delete the project.

## 5. If something fails

Send me the audit line, not a token. Open **Settings**, the audit log (or ask the assistant "show the audit lines of cloud_drive") and copy the lines that start with `cloud_drive`. They hold the step (`sign-in started`, `signed in`, `write name 5 bytes`, `trash name`, `refuse ...`) and file names and sizes, never a token, the client secret, the sign-in address or file contents. Also tell me the sentence the Files app showed (they are plain words, e.g. "Connect Google Drive again", "Your Google Drive is full").

Common ones:
* *"Google Drive is not set up yet"*: one of the two vault entries is missing or misspelled (the names must be exactly as above).
* *"Google does not know this client id and secret"*: a copy mistake in the vault entries, or they are from another project.
* *Google page says "Access blocked" or "Error 403: access_denied"*: your address is not on the Test users list, or the app was published; check section 1 step 5.
* *Google page says "redirect_uri_mismatch"*: the client is not of type **Desktop app**; create a new client of that type.
* *"Google sent no refresh token"*: remove IYAKKI at <https://myaccount.google.com/permissions> and connect again.
* *Files shows only files IYAKKI made*: that is the default access; use the read-only switch to see the rest.

## 5b. Second way: a service account key (no browser sign-in), as many as you like

Use this when you do not want a Google sign-in, or for a drive that belongs to a project or a team. A **service account** is a robot user of its own with an email address. It sees only what you SHARE with that address, so there is no consent screen, no refresh token and no test-user list. IYAKKI trades the account's key for a short access token (about an hour, kept in memory only, never written down) and asks again before it ends. Both ways can be on at the same time, and you can keep several service accounts: each is its own place in Files with its own access and its own switch.

**Status:** like everything here, tried against a FAKE Google only. No real Google call has been made yet.

1. **Create the account.** In the Cloud Console (<https://console.cloud.google.com/>), pick your project (or make one, step 2 of section 1). Menu, **IAM & Admin**, **Service accounts**, **Create service account**. Name it (for example `iyakki-work`). You need no role for Drive: skip the optional steps and press **Done**.
2. **Turn the Drive API on** for that project: menu, **APIs & Services**, **Library**, **Google Drive API**, **Enable** (if you did it in section 1 for the same project, it is on already). If it is off, IYAKKI says "The Google Drive API is not turned on for the service account's project".
3. **Download the key.** Open the account, tab **Keys**, **Add key**, **Create new key**, type **JSON**, **Create**. Google downloads a file. It is a SECRET: anyone with it can act as the account. Do not put it in a chat, an email or the repository.
4. **Share the folder with the account.** Copy the account's email (`something@your-project.iam.gserviceaccount.com`, shown on the account page and in the key file as `client_email`). In Google Drive open the folder, **Share**, paste that address, and choose **Viewer** (read only) or **Editor** (if you will turn on full access). An account sees nothing until something is shared with it.
5. **Store the key in IYAKKI.** Easiest (F-SDK-9950g): Settings, **Account & people**, **Google service accounts**, **Add a key**: type a label (lowercase letters, digits, dash, underscore) and paste the whole JSON file into the masked field; the page lists the labels with on or off, turns each on or off and deletes each after a question, and never shows a key (the assistant has `google_service_accounts_status`, `google_service_account_add`, `google_service_account_switch` and `google_service_account_remove`; the last three ask, and it can never read or type a key). By hand instead: Settings, **Account & people**, **Vault**, **New**. **Name:** `cloud/google-drive/service-account/<label>`, where `<label>` is a short name you choose (letters, digits, dot, dash, underscore; for example `cloud/google-drive/service-account/work`). The `/` makes the folders of the vault tree: cloud drive, google drive, service account. **Value:** open the downloaded JSON file in a text editor, select ALL of it (from the first `{` to the last `}`), copy and paste it. Save, then delete the downloaded file. For a second account use another label. Each entry can be switched off and on, and deleted, on that page; the assistant can list the accounts (labels and email addresses, never the keys) and switch one on or off, but it can never read or type a key.
6. **Open Files.** Each switched-on account is a place named `Google Drive: <label> (<email>)`. Choose it and press **Allow**: IYAKKI checks the key and asks Google for a token right then, so a wrong key, a wrong clock or a closed API is said at once. The top shows the folders shared with the account.

**Access.** Every account is **read only** (`drive.readonly`) until you press **Full access** (or ask the assistant; it asks you first). Full access (`https://www.googleapis.com/auth/drive`) lets IYAKKI add, rename and trash files, but only where the account is an Editor. Why not `drive.file` as in the sign-in way: that scope only shows files the app itself made, and a service account made none of yours, so it would show nothing. Changing the switch takes effect at once (a new token with the other scope); nothing is signed in again. Nothing is deleted for good: trash only.

**Switch off, delete.** **Disconnect** (or the switch) turns the account off and drops its token; the key stays in the vault. To delete: delete the vault entry on the Vault page, and delete the key in the Cloud Console (Keys, the bin) to end it at Google too.

If something fails:
* *"That vault entry is not a Google service account key"*: you pasted something else; paste the whole JSON file (it has `"type": "service_account"`).
* *"The private key ... cannot be used"*: the file was cut or changed; download a new key.
* *"Google does not accept this key"*: the key was deleted or disabled in the Cloud Console; make a new one.
* *"the computer clock is off by N seconds"*: set the date and time on this computer.
* *"The Google Drive API is not turned on ..."*: step 2.
* *"Nothing is shared with this service account yet"*: step 4.
* *"This account has no key in your vault any more"*: the vault entry was deleted or renamed.

## 6. For the developer: pointing the same code at a test server

The addresses of Google are in `crates/iyakki-agent/src/gdrive.rs` (`Endpoints::google()`). A test or a developer can set the environment variable `IYAKKI_GDRIVE_TEST_BASE=http://127.0.0.1:PORT` for the core process to send every Google call (sign-in page, token, revoke, Drive) to a fake server on the loopback address; any other value is ignored. A person never sets it, and the real run needs no change.
