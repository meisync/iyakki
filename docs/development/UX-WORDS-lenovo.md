# Settings page words that may confuse a person (lane W2, part A)

Review of the page text in the crates `iyakki-app-settings-{account,agents,browser,cluster,data,developer,firewall-shares,look}` (`src/*.rs`, test files skipped), written before any change. Each current text is quoted from the source (shortened with "..." where long). Worst first. The rubric is `docs/development/UX-SETTINGS-AUDIT-2026-12-03.md`. The other half of the crates is in `docs/development/UX-WORDS-macmini.md`.

Rule kept: the trusted dev computer switch (`developer.rs`, "TRUSTED DEV COMPUTER") is not changed (owner rule), so it has no row here.

| # | File and line | Current text | Proposed plain text | Why |
|---|---|---|---|---|
| 1 | developer/src/developer.rs:655 | "[x] Allow restarts from this computer without asking (...). Tap to stop." | "Allow restarts from this computer without asking: on (...). Tap to turn off." | Checkbox drawn as text. |
| 2 | developer/src/developer.rs:656 | "[ ] Allow restarts from this computer without asking (...). Tap to allow." | "Allow restarts from this computer without asking: off (lasts as long as this developer connection; ...). Tap to allow." | Checkbox drawn as text. |
| 3 | developer/src/developer.rs:666, 668 | "[x] Keep until I switch it off: ..." / "[ ] Keep until I switch it off (...)" | "Keep until I switch it off: on. Developer mode stays on until you switch it off. ..." / "Keep until I switch it off: off (also keeps developer mode on ...). Tap to keep." | Checkbox drawn as text. |
| 4 | developer/src/developer.rs:677 | "[x] Patches without asking (...): ... Tap to stop." | "Patches without asking: on (...). Tap to turn off." | Checkbox drawn as text. |
| 5 | developer/src/developer.rs:633, 651 | "[x] debug  look at the screen and logs" (format "[{}] {}  {}") | "Look at the screen and logs: on" / "...: off" | Checkbox text; the label has no real switch. |
| 6 | developer/src/developer.rs:499 | "Port {} (TLS) . next switch-on switches off {} . tap to change (h)" | "Port {} (secure). Next switch-on: switches off after {}. Tap to change." | Key letter; "TLS" jargon; stray full stops. |
| 7 | developer/src/developer.rs:559 | "Firewall: only the address of each paired computer is let in (default). Tap to allow the whole network ... (any computer there could then reach the port; only paired keys can act)." | "Firewall: only each paired computer's address gets in (default). Tap to allow its whole network; only paired keys can act." | Over 200 characters in one control. |
| 8 | developer/src/developer.rs:608 | "Relay certificate fingerprint: {pin} . tap to type it. An https relay is only used for the certificate you name here." | "Relay certificate fingerprint: {pin}. Tap to type it. The relay is used only with this certificate." | Stray full stop; "https relay" reads as a term. |
| 9 | developer/src/developer.rs:288 | "No pairing code is showing: press p first." | "No pairing code is showing. Choose Pair a computer first." | Key letter in a sentence. |
| 10 | developer/src/developer.rs:496 | "Developer mode: Off: nothing listens, every request is refused" | "Developer mode: off. Nothing listens, and every request is refused." | Two colons in one line. |
| 11 | developer/src/ports.rs:267, developer/src/ports.rs:833 | "This connection cannot be tried before it is saved: save it, then press Test." | "This connection cannot be tested until it is saved: save it, then choose Test." | Key-style wording for a button. |
| 12 | developer/src/git.rs:714 | "No connections or keys yet. Press a to connect Git or Gitea, n to make an SSH key, or i to import one you already use." | "No connections or keys yet. Choose Add connection to connect Git or Gitea, or Import key to bring in a key you already use." | Key letters for visible buttons. |
| 13 | data/src/storage.rs:209 | "{mode} Tap or press u to switch (next start)." | "{mode} Tap to switch (applies at the next start)." | Key letter; "(next start)" unclear. |
| 14 | data/src/backup.rs:206 | "Open a backup file first (o)." | "Open a backup file first." | Key letter that is not needed. |
| 15 | data/src/ports.rs:589 | "Type the drive name ({n}) and its size ({s}) exactly as shown, or press Esc." | "Type the drive name ({n}) and its size ({s}) exactly as shown, or cancel." | Key name in a sentence. |
| 16 | account/src/vault.rs:35 | "LOCKED: sign in with your password, or press u to unlock it here (or R to start a fresh one)" | "LOCKED: sign in with your password, unlock it here, or start a fresh one" | Key letters u and R. |
| 17 | account/src/enchome.rs:302 | "Container: {cn} (a file on the data drive; the file is sparse, ...)." | "Encrypted file: {cn} (on the data drive; it only takes the space you use)." | "Container" and "sparse" are internal terms. |
| 18 | agents/src/agents.rs:486 | "Raw kubectl, k3s, kubeadm and docker rm are refused: cluster work goes through IYAKKI's tools." | "Direct cluster commands are refused: cluster work goes through IYAKKI's own tools." | Tool and program names shown to the person. |
| 19 | agents/src/agents.rs:485 | "Resumes by itself after a restart: nobody (press s to let this agent; interrupted work waits for you on the Features screen)." | "Resumes by itself after a restart: nobody. Turn it on here; interrupted work waits for you on the Features screen." | Key letter in a sentence. |
| 20 | agents/src/agents.rs:488 | "IYAKKI's tools (...) and its approvals are offered to it over a private local socket; every action is audited. ... v: make it a read-only advisor." | "IYAKKI's tools and approvals are offered to it privately on this computer; every action is logged. ... You can make it a read-only advisor here." | "socket" and "audited" are internal; key letter v. |
| 21 | agents/src/agents.rs:490 | "Advisor mode: ... cannot hold it to an approval policy ... v: let it use IYAKKI's tools." | "Advisor mode: ... cannot hold it to an approval policy ... You can let it use IYAKKI's tools here." | Key letter v. |
| 22 | agents/src/agents.rs:493 | "Login (l) runs the vendor's own sign-in ...; Logout (o) signs out; V moves a login that sits in a plain file into your vault." | "Login runs the vendor's own sign-in and shows its address, code and a QR code. Logout signs out. Move a login kept in a plain file into your vault here." | Key letters l, o, V. |
| 23 | agents/src/assistant.rs:80 | "Cannot read the Waiting settings from the core. This does not mean there are none: press Retry." | "Could not load the waiting settings. This does not mean there are none. Choose Retry." | "the core" is internal; key word in sentence. |
| 24 | agents/src/ports.rs:492 | "Sharing ... the context of {} in CLAUDE.md / AGENTS.md (between the iyakki:context markers)." | "Sharing ... the context of {} in CLAUDE.md / AGENTS.md." | Internal marker name. |
| 25 | agents/src/appevents.rs:100 | "No app listens to events yet. An app registers for the events it needs; you see each one here and can switch it off." | "No app is listening for events yet. Each app asks for the events it needs; you can switch each one off here." | "registers" and "listens" are developer words. |
| 26 | agents/src/appevents.rs:89 | "Take the permission {} needs for {} away? The registration ends and the app is told." | "Take away the permission {} needs for {}? The app stops getting that event and is told." | "registration" is internal. |
| 27 | agents/src/appevents.rs:142 | "{} registration(s), {} waiting" | "{} event(s) set up, {} waiting" | "registration" is internal. |
| 28 | agents/src/hostaccess.rs:139 | placeholder "how it is listed: host:<name>" | placeholder "how it is listed here, for example Photos" | Shows the internal "host:" prefix. |
| 29 | agents/src/hostaccess.rs:259, 407 | "No folder is shared. Press a to share one (read-only), or i to import files." | "No folder is shared. Share one here (read-only), or import files." | Key letters for visible buttons. |
| 30 | browser/src/desc.rs:89 | "...When this is off, scripts run only on the sites you allow (press j on a page)." | "...When this is off, scripts run only on the sites you allow. You can allow a site from its page." | Key letter in a sentence. |
| 31 | browser/src/desc.rs:134 | "None downloaded yet. Download fetches EasyList and EasyPrivacy from easylist.to; both are free, and nothing is shipped with the system." | "None downloaded yet. Downloading fetches the free EasyList and EasyPrivacy lists from easylist.to. Nothing comes with IYAKKI." | "shipped with the system" is jargon; sentence too long. |
| 32 | browser/src/desc.rs:175 | "Nothing is shipped: the list is yours." | "Nothing comes with IYAKKI: the list is yours." | "shipped" is jargon. |
| 33 | cluster/src/ports.rs:489 | "Hidden in IYAKKI: it is not probed, listed or used by any tool. The kubeconfig file is untouched; select the hidden row and press h to show it again." | "Hidden in IYAKKI: it is not checked, listed or used by the assistant. Its connection file is untouched. Select it and show it again." | "probed", "tool", "kubeconfig", key letter h. |
| 34 | cluster/src/ports.rs:510 | "Give the profile a name and the vault entry." | "Give the profile a name and a secret from your vault." | "vault entry" is internal. |
| 35 | cluster/src/ports.rs:365, 523 | "Press t to test the connection." | "Test the connection to check it." | Key letter in a helper line. |
| 36 | cluster/src/devcluster.rs:340 | "A hidden cluster is never probed. Show it first (h), then test it." | "A hidden cluster is never checked. Show it first, then test it." | "probed" is jargon; key letter. |
| 37 | cluster/src/devcluster.rs:349, 361 | "That cluster is hidden. Show it first (h)." | "That cluster is hidden. Show it first." | Key letter. |
| 38 | cluster/src/fleet.rs:228 | "This computer is in no fleet yet: press c to create one." | "This computer is in no fleet yet. Create one first." | Key letter. |
| 39 | cluster/src/fleet.rs:344 | "No fleet yet. Press c to create one, or j to join one." | "No fleet yet. Create one here, or join one." | Key letters. |
| 40 | cluster/src/fleet.rs:117 | "...it left TLS: set its new address (a)" | "...it no longer uses a secure link: set its new address." | "TLS" jargon; key letter. |

## Status (lane W2 part A, branch `lane-w2-words-a`)

Fixed with a test that asserts the new words (red run first where the lane was run that way; see the commit messages and the lane report):

* Rows 1 to 10 and 12 (developer crate, commit f713040fb). Row 2 keeps the source's "(lasts as long as this developer connection; ...)" clause. Row 5 is the scope switches only; the core-contract rows (`[x] settings:read`) still show internal scope ids and are not changed.
* Row 16 (account, commit 47384cb57). The LOCKED line keeps its capitals as a status word.
* Rows 25, 26, 27, 23 (agents, commit 16190ce0e).
* Rows 35 to 39 (cluster, commit 36ea03867).

Not fixed in this lane, with the reason:

* Row 11 (developer ports): the message is returned by a port call that no test reaches yet.
* Rows 13 to 15 (data), 17 to 22 (account, agents page), 28 to 34 (agents, browser, cluster): the sentence is on a page with no test that reads it; the fix needs a frame or a port fixture first. They stay as listed above.
* Rows 30 to 32 (browser help text): the help lines are not read by a browser test yet.

## Limits of this review

* Done by reading the source strings that matched jargon and key-letter patterns, not by reading every line.
* Not in this table (already in the lane's list for a later pass): `cluster/src/registry.rs:129` ("Only administrators change the cluster registry."), `data/src/updates.rs` and `account/src/enchome.rs:106` ("Export as a LUKS2 file").
* Tool descriptions (`ToolSpec::new(...)`) are for the assistant, not the page, and are not reviewed here.
* Classic screens under `crates/iyakki-apps/src/apps/` are not touched.
