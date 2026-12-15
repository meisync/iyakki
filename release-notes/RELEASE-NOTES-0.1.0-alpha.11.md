# IYAKKI 0.1.0-alpha.11: release notes

*An OS for agents.* The release after [alpha.10](RELEASE-NOTES-0.1.0-alpha.10.md), cut on 2026-11-30. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

## The main change: the screen program is separate from the core

In the default image the core (process 1, `iyakki`) now serves a socket, and the screen program (`iyakki-ui`) is a separate supervised program that talks to it.
The core hot-restarts in place (a new core answers in about four seconds and goes back by itself if it is not healthy in twenty), and the screen program restarts in
about a second, with the person kept signed in in developer mode. Most of what the screen program needs from the core is now served as objects of the core that act
for the account of the connection (the screen sends words only; the core checks the account's rights, does the work and writes an audit line of names).

Served this way since alpha.10 (each has tests over a real socket or the golden list of the facade; the Linux-only socket tests have **not** all been run, see below):

* Startup list (the screen program no longer shows an empty registry), sign-in of the coding agents (Claude Code, GitHub Copilot), quick install and the installs of tools,
  Radio (list and play), the Chat tool limit (32 tools per session), the AI IDE no longer crashes when the program has no task runner.
* The core's program runner (`CoreExec`): the AI IDE terminal and the Git, cluster and chat-link pages run programs again. Full terminal level only, folder inside the
  account's write scope, environment names that load code refused, audit by program name only. Checked on the Mac mini 2018 (`git --version` ran).
* The clock from the network (`CoreNtp`), the hardware firmware card (`CoreHwFirmware`), the GPU page, four of the seventeen sound-probe calls, the Browser's graphics
  settings, the client devices' permissions and the wake word's browser-session flag.

## Git

* The assistant's clone tool takes `ssh://` addresses with a key the person bound to that host in the vault; the approval card names the key, an unknown or changed host key
  is refused (only the person trusts a host, in the Git tile), the key itself never shows.
* **Clone from address…** in the Git app (key C or the button): paste an https, ssh, scp-style or local address; the form says how it understood it, refuses `http://` and a
  token inside an address, shows which vault key is used, shows the host-key fingerprint before anything is copied, and offers *Open as AI IDE workspace* after the clone.
  The AI IDE's own Git tab has no Clone button yet (F-SDK-7402).

## The AI IDE built part of the split itself

On 2026-11-30 the remaining split work was handed to GitHub Copilot in the AI IDE on the Mac mini 2018, one accessor at a time with the lead reviewing every
diff. Done that way, with real-socket tests on Linux: the workspace lock (`workspace_locks`, released through the core and when the screen program's
connection ends), the project-context instructions (`context_intent`, with a core-held undo token) and the speech engines of Settings -> Voice (`host_engines`:
the program and player come only from the saved setting, never from the screen). The AI IDE got an edit tool (`edit_file`: replace one exact piece of text, shown
as a diff on the approval card), and two approvals asked at once are now shown one card at a time (KI-1104).

## Also in this release

* The Git app's Clone from address (https, ssh, scp-style, local) and the core serving the Git jobs to the screen program (KI-3902): an ssh clone of a private
  repository worked end to end on the Mac mini 2018 with the vault key and the host-key question.
* The AI IDE's Git tab stages, unstages, stages all and commits (nothing is pushed).
* Chat: the assistant runs as the person signed in, also on the screen program's second socket (KI-3903). Chat still needs a model provider on the machine.
* Settings -> This computer -> Startup disk was already served by the core behind the administrator gate; the split golden no longer lists it by mistake.

## Other

* Raspberry Pi 5 and Jetson Nano items, Files for drives, a tree for Radio and the model chooser, a Files app that merges local, host, SFTP and object storage, Google Drive and
  OneDrive are queued for alpha.12 (see the work queue).
* Developer input: text that starts with `-` can be sent after `--`; the text limit is 2048 characters.

## Not done, and not proven (read this)

* 17 or more accessors of the screen program's facade still answer a quiet default ([KI-1097](../KNOWN-ISSUES.md)); `startup_disk` and `keyboard_apple` (the screen would hand the
  core a folder), `browser_headers` (header values come from the vault) and thirteen sound-probe calls are not served.
* An approval is asked before the call is checked ([KI-1105](../KNOWN-ISSUES.md)); IDE background tasks ([KI-1103](../KNOWN-ISSUES.md)); after an in-place restart of the core the
  external agents are not detected again until "Look again" in Settings -> Agents ([KI-3905](../KNOWN-ISSUES.md)); Fetch and Pull of a shallow clone change nothing and say
  nothing ([KI-3904](../KNOWN-ISSUES.md)).
* Linux-only tests over the real socket for the new served objects (`remote_exec_real`, `remote_ntp_real`, `agent_facets_served_real`, `remote_media_facets_real`) were
  written but not all run before the cut; on a Mac only unit tests and the golden list ran.
* Tried on real machines: the Mac mini 2018 (browser, Radio, GitHub Copilot sign-in and use in the AI IDE, Node.js install, the terminal). Not tried: the SSH clone from the
  Git app against the real Gitea.
* Sign-in after a core hot push, and a few other items, keep their open known issues.
