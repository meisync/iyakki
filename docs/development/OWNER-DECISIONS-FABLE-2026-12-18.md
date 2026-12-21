# Owner decisions taken by delegation, 2026-12-18 (lane fabledec)

The owner handed the open owner decisions to the model to decide ("Give these to fable to decide for us"). This page holds the decisions. It changes no code,
no row and no known-issue entry: each decision names the follow-up change, and the lane that makes that change edits FEATURES.md and KNOWN-ISSUES.md then.

Read at the head of `integration/beta.2-m3` (c016684b8). Nothing was built or run for this page; every statement about code comes from reading the files named.

Rules every decision was held against: security first; Apache-2.0 or other permissive licences only; build in-house; everything through the core with
permission and a log line; never fail silently; nothing that needs the owner's secrets; third-party tools only by a person's click. Items about DRM, a vendor
login or a vendor account stay with the person and are listed in section 4, not decided.

## 1. The decisions in one line each

| Id | Item | Decision |
|---|---|---|
| D-FABLE-01 | KI-3987, TCP 8443 | CLOSED by default. The port is open only while a web front end listens, by a rule the listener owns. |
| D-FABLE-02 | KI-3999, firewall Delete | A confirm step, yes: the same `Yes, remove` card the simple view already shows, in Advanced and in Outgoing. |
| D-FABLE-03 | KI-1043, flow assistant redactor | Redact every input value of 3 characters or more; a value the flow marks secret that is shorter stops the assistant for that run. |
| D-FABLE-04 | KI-9701, `dev input text` | Both halves: `input text` refuses when no text field has the focus, and opening the pairing window from injected input always asks the person at the machine. |
| D-FABLE-05 | F-SDK-9103 / F-SDK-9103a / KI-4320, Linux app root | System folders come from the app's OWN SANDBOX (what `linuxapps_init.rs` does). The app's root `<home>/.data/<appid>/` is bound into the sandbox as its data folder. `bind_plan` is not used for Linux apps. |
| D-FABLE-06 | KI-6522, plain http with a key | Stays loopback only. Add the send-time check; private addresses and `.local` are not allowed for plain http with a key. |
| D-FABLE-07 | KI-34201, a shell for Claude Code's Bash | No bash and no zsh in the image. The in-house `bash` script of KI-34600 is the route; if the device run fails, Bash is refused with a clear sentence. |
| D-FABLE-08 | F-CORE-23 / KI-720, rustdoc scanner | No nightly compiler in the gate. The text scanner is the surface gate for good; the rustdoc scanner leaves the row as a parked row. |
| D-FABLE-09 | F-SDK-9999q, emulator pairing | A separate emulator build of the same image with the auto-pair code behind a cargo feature; no released image carries that code. |
| D-FABLE-10 | F-SDK-7804, F-SDK-5903b, pinning a server certificate | A pin is the person's yes to one fingerprint for one host and port, given on a hard-ask card in one place only; a changed certificate is refused, never replaced by itself. |
| D-FABLE-11 | KI-7701, VPN warning in the doctor | No warning for a profile that is stopped AND switched off. The warning is only for a profile switched on that is not connected. |
| D-FABLE-12 | F-BROX-29c, where a secret is typed for a passkey | In a field of the core's own approval card, never in the app or the page; an additive core API. |
| D-FABLE-13 | F-FLEET-57c, whose clock counts | The master's clock at the moment it receives an entry orders the log; the host's own time is kept beside it as the host's claim. |
| D-FABLE-14 | F-FLEET-64, role-based review policy | The policy can only add a check. Only an administrator sets it; a missing reviewer means the merge waits; an administrator may override with a hard ask and a log line. |
| D-FABLE-15 | F-SDK-9913b, keyless models in two more choosers | Yes: the same group, the same words and the same consent in the TALES chooser and in Settings, Agents. |
| D-FABLE-16 | F-CLIENT-18, focused region in the stream | A rectangle in screen coordinates, never a widget id. |
| D-FABLE-17 | F-QA-26c, espflash, 7zip, cluster image digests | They do NOT become `none-vendor`. The manifest generator learns to list `version` rows that carry fixed digests. |

## 2. The five items asked for

### D-FABLE-01: KI-3987, TCP 8443 is closed unless a front end listens

**Choice.** A fresh install has no firewall preset on. TCP 8443 (or the chosen port) is open only while a web front end really listens, and only by a rule that
the listener owns and that goes when the listener stops.

**Reason.** A port a person never asked for is one more open door, and on a cloud machine the preset opens it to everyone. The Remote access switch already
works the right way (`iyakki-fw::webrule`: the rule exists only while the switch is on and is gone when off). The front end started at boot and the first-run
adopt page already register a way to be closed (`register_boot_door`); they only lack a rule of their own, and that is why the preset was kept. Naming the preset
on the first-run screen would leave the port open for everybody who does not read that screen.

**Follow-up change.**
* `crates/iyakki-fw/src/model.rs`: the default `Config` has `presets: vec![]` (today `vec![Preset::RemoteDesktop]`).
* The boot front end (`crates/iyakki-core/src/web.rs`) and the adopt page (`crates/iyakki-remote/src/adopt_server.rs`) each make their rule through
  `webrule::plan_with` with their own reason text, and their registered stopper removes it. On a machine with a screen the rule allows the private networks only.
  On a machine with no screen (`Ctx::cloud`) the boot front end's rule allows any address, because there the web desktop is the only way in; that case is listed in
  the firewall with a reason that says so.
* An update of an existing install: when the preset is on, the Remote access switch is off and no front end listens, the preset is switched off once, with an
  audit line and a notice that says what was closed and how to open it again. When a front end listens, its own rule takes over first, so nobody is cut off.
  A person who switches the preset on by hand afterwards keeps it.
* The preset stays in the list as a manual choice; its help text says it keeps the port open also while nothing listens.
* Tests: the default has no preset; the boot and adopt rules exist only while their listener lives; the cloud case; the one-time update step and its notice.
  A guest run: a port scan from a second guest finds 8443 closed after a fresh install and open after the switch goes on.
* Closes KI-3987 (row F-WEB-14) and the open half of security review S-4. KI-3964 is not touched.

**Risk.** A cloud machine whose boot front end fails to start has no rule; but then nothing listens either, and SSH is not changed by this. Any test, scenario or
recipe that reaches 8443 without the switch or the boot option will fail and must switch Remote access on first. The update step changes a firewall setting without
the person asking; it only closes an unused port and says so.

### D-FABLE-02: KI-3999, Delete in the firewall asks first

**Choice.** Delete asks. In the Advanced view and in the Outgoing view, `d` opens the same confirm card the simple view already uses (`Dialog::ask`, button
`Yes, remove`, the dangerous style), naming the rule; only the confirmation removes it.

**Reason.** The simple view of the same page asks and the two other views do not (`crates/iyakki-app-settings-firewall-shares/src/firewall.rs`, the `'d'` arms):
one page should not have two habits. It is true that the removal is only a draft until Apply and that Apply has Keep and Revert, so the harm is limited; but a
deleted outgoing rule is often a block, and a draft with a block missing looks the same in the list as before. Git keys and vault secrets already ask
(KI-4000, KI-4038). An undo line was the other choice; it is not taken, because it would be a third habit.

**Follow-up change.** Two new `Act` cases beside `Act::Remove` (a rule of the Advanced view by id; an outgoing rule, forwarding rule or port forward by kind and
id); the card text names what goes and says `not applied yet`. On/off (`x`) keeps working with no card. The tests that press `d` and expect the rule gone (about
eight, counted by the security triage of 2026-12-18) add the confirmation; new tests: Cancel changes nothing, the card names the selected row. The chat tools
are not changed (they ask already). Closes KI-3999. The entry names row F-SDK-391, which is the Git and SSH keys page; the firewall page is row F-SDK-400, so the
entry's row is corrected in the same change.

**Risk.** One more key press per removal; scripted runs (`dev input`, autotest scenarios) that delete firewall rules must answer the card.

### D-FABLE-03: KI-1043, the flow assistant redacts from 3 characters

**Choice.** `strings_of` in `crates/iyakki-flow/src/assist_run.rs` takes every text input value of 3 characters or more (counted in characters, as
`Redactor::add` in `host.rs` counts), not 4 bytes or more. A value shorter than 3 characters is not redacted, and the doc comment of `redactor_for` says so. When
the flow declares an input as secret and its value is shorter than 3 characters, the assistant is not used for that run and the run's notice says why.

**Reason.** The two halves of one redactor must agree, and the stricter number is the one the redactor itself already accepts. Redacting 1 and 2 character values
would replace ordinary letters all over a text and make the assistant's answers unreadable, so it protects nothing in practice. A secret that short cannot be
protected by replacement at all, so the honest answer is not to send that run to a model, and to say so.

**Follow-up change.** The threshold and the comment; a test with a 3 character input (it reaches neither the model text, nor a stored reason, nor the audit line),
a test with a 2 character plain input (stays readable), and a test that a short secret-marked input switches the assistant off for the run with the sentence
shown. The flow input model has no secret mark today (none was found in `crates/iyakki-flow/src`); credentials already go by vault reference only. So the third
part needs a small additive field on a flow input, and until that field exists the first two parts close the entry. Closes KI-1043 (it has no row; the test is
cited from the flow assistant's row when the change is made).

**Risk.** A 3 letter input such as `the` or `yes` is now replaced by `***` wherever it appears in what the model sees for that run, which can blur an answer. That
is the same effect 4 letter inputs have today, one step further.

### D-FABLE-04: KI-9701, `dev input text` needs a text field, and pairing from injected input asks

**Choice.** Both fixes of the entry, not one. (a) `dev input text` is refused with a plain sentence when the screen state shows no focused text field; letter
shortcuts are sent with `dev input key`, which exists. (b) Opening the pairing window (`DevAction::StartPairing`, `StartPairingWith`,
`AllowPairingThroughFirewall`) when the key or tap came through the developer channel is a hard ask for the person at the machine, and the "Trusted dev
computer" grant does not answer it.

**Reason.** (a) is the cause: text went to a page instead of a field and was read as shortcuts, which is blind input, and the tool should refuse instead of
guessing. (b) is the harm: a paired computer, by a typing mistake or on purpose, opened a way for one more computer to pair and opened firewall ports, with nobody
at the machine asked. Trust given to one computer must not be able to hand trust on to another computer; that is the one approval the trusted switch should
never cover.

**Follow-up change.**
* The core side of the developer input (`crates/iyakki-agent/src/devmode/api.rs`, `InputEv::Text`) checks the same state `dev state` reports (`focused`) and
  answers a refusal such as "No text field has the focus. Click a field first, or use `input key` for a shortcut." The check is in the core, not only in the
  client, so an older or other client is refused too. The client prints the sentence and exits with an error.
* The core marks input events that come from the developer channel; the developer page's pairing actions, when started by such an event, go through a hard-ask
  card on the device that names the paired computer that sent the input. The pairing tools join the list of things the trusted grant never answers
  (`crates/iyakki-agent/src/devmode/tests_trusted.rs` gets the test).
* Tests: text with no focused field is refused and nothing reaches the page; text into a focused field works as before; a password field stays hidden in the
  answer; `p` sent by `input key` over the developer channel shows the card and Deny opens no code and no firewall rule. Then a real run on one device.
* Closes KI-9701 (row F-SDK-390).

**Risk.** Scripts and scenarios that used `input text` to press letter shortcuts stop working until they use `input key`; this is wanted. Pairing a second
computer cannot be driven hands-free through the developer channel any more: a person taps once. The emulator's pairing is a different route (D-FABLE-09).

### D-FABLE-05: F-SDK-9103, F-SDK-9103a, KI-4320: a Linux app's system folders come from its own sandbox

**Choice.** A Linux app keeps the sandbox that `crates/iyakki-linuxinit/src/linuxapps_init.rs` builds: its own root folder with its own system folders, entered
by `pivot_root`, with nothing of the host reachable. The host's `/usr`, `/lib`, `/bin`, `/sbin` are NOT bound into a Linux app. The app's root
`<home>/.data/<appid>/` is bound read-write into that sandbox as the app's data folder (`rw,nosuid,nodev,noexec`), and it is the only folder of the person the app
gets without a picker or a share. `Roots::bind_plan`, `RealNs` and `spawn_in_ns` are not called by the Linux app launcher.

**Reason.**
* It is the only one of the two that can run the apps. The image's own programs are BusyBox with its C library; a Linux app is a Debian program that needs its own
  C library, its own `/usr` and `apt`. With the host's system folders bound read-only it would not start, and `apt install` could never write.
* It is the stronger wall. The sandbox route has user, mount, pid, uts, ipc and network namespaces, a cgroup with limits, dropped capabilities, `no_new_privs`
  and a seccomp list, and the host is detached after the pivot. The `bind_plan` route is an unshare with binds and a chroot, and it shows the host's programs to
  the app, including whatever is set-user-id in them. Security first chooses the first.
* It keeps what the person was promised by F-APPFS-01 in the part that matters: the app's own data in one folder of the home, nothing else of the home, every
  other file only through a picker or a share, each logged.
* It works on every board. The Pi 5 image has no `unshare` program and the shell user may not mount (looked at 2026-12-10); the sandbox route uses system calls
  from the core's own child and was proven on real machines.

**Follow-up change.**
* `iyakki-agent` linuxapps: when it builds the `Spec` of a run it calls `Roots::ensure` for the app id and adds one `Bind` from `<home>/.data/<appid>/` to a fixed
  place inside the sandbox (the sandbox user's home folder), read-write. `linuxapps_init.rs` mounts that bind with `nosuid,nodev,noexec`. The checks of
  `bind_plan` that still apply are reused, not copied: a bad id, no root, a root that is a link are refused in words before anything starts.
* F-SDK-9103a is rewritten to say this (the launcher binds the app's root into the sandbox; system folders from the sandbox) and leaves the parked list; it is
  ordinary code plus one run on a Linux guest: a file written by the app in its data folder is in `<home>/.data/<appid>/`, a second app cannot see it, and
  nothing else of the home is visible. KI-4320 closes with that run.
* F-SDK-9103 stays as written and tested (the plan, the real steps, the child), and its notes say what it is for: a program that brings no system folders of its
  own (a helper built for the image itself). It is not the Linux app route. No test of it is removed. Its Test number does not rise because of this decision.
* F-APPFS-01 gets one sentence: for a Linux app, `/` is the sandbox's own system and the app's root is its data folder there. The usage count and "remove with
  data" count and remove both the sandbox folder and the app's root.

**Risk.** For a Linux app the words "sees only its root as `/`" are not literally true any more, so the row text must be honest about it. The sandbox's own system
folders are a second place where an app keeps bytes; a removal that forgets one of the two leaves data behind. `noexec` on the data folder stops a program the app
downloads there from running; apps that need that install into the sandbox instead, and a person may not switch `noexec` off per app without a separate decision.

## 3. Other open rows and entries that named an owner decision

Found by a search of FEATURES.md and KNOWN-ISSUES.md for "owner decision", "owner decides", "the owner's decision" and "not decided". Many hits are history
(decided long ago) and are not repeated. The twelve below are still open and block an Impl or a Test number.

### D-FABLE-06: KI-6522 (row F-AI-01): a provider key over plain http stays loopback only

**Choice.** No exception for private addresses or `.local`. The missing send-time check is added.
**Reason.** A key in a Bearer header over plain http is readable by every machine on that network, and a name on a local network can be answered by anyone.
A model server on another computer of the network can use https with its own certificate, or run with no key. The open hole is the provider saved before the
rule: it still sends.
**Follow-up.** In the agent's `providers.rs`, a request that would carry a key over plain http to anything but this computer is refused before it is sent, with
the sentence the save form uses, and an audit line; a test with an old saved provider. Closes KI-6522.
**Risk.** A person with a keyed plain-http model server on the home network must move it to https or drop the key; the sentence must say that.

### D-FABLE-07: KI-34201 (row F-EXTA-02): no bash and no zsh in the image

**Choice.** bash is GPLv3 and does not go into an Apache-only base. zsh is permissive but is a large program added for one vendor tool, so it does not go in
either. The in-house script named `bash` that hands over to the image's own shell (KI-34600, written) is the route. If the device run shows Claude Code's Bash
misbehaving with it, the fallback is fixed now: its Bash is refused before its card with a sentence that names `run_command` and `job_start`.
**Reason.** Licence rule, image size rule, build in-house. A person who wants real bash can install it by their own click like any third-party tool; the code
already uses a real bash or zsh when one is found.
**Follow-up.** The run on the device named in KI-34600; then close KI-34201 as decided (not as fixed by a shell in the image) and correct the wrong comment in
`extagent/proc.rs`. If the run fails: the refusal with its test, and KI-34600 says so.
**Risk.** A script written for bash that the image's shell does not understand fails inside the tool with a confusing message; the fallback is there for that.

### D-FABLE-08: F-CORE-23 and KI-720: the text scanner is the gate, no nightly compiler

**Choice.** No pinned nightly compiler is added to the build or the gate. The rustdoc scanner is split off as a planned, parked row and F-CORE-23 is rated
without it.
**Reason.** A nightly compiler in the gate is one more tool to pin and to trust, its output format is not stable, and the text scanner already is the gate. The
row has waited on this since 2026-11-19 for a second check of the same thing.
**Follow-up.** Split the scanner into a new parked row (start it when the rustdoc output is stable on the release compiler); F-CORE-23's notes drop it from
"not 100"; KI-720 closes as decided. What still keeps F-CORE-23 below Test 100 is only the golden files from a real older release.
**Risk.** The text scanner can miss a public item made by a macro. Mitigation in the same change: a test that fails when a public macro in the core API crates
makes items the scanner's list does not show.

### D-FABLE-09: F-SDK-9999q: the emulator pairs by code that no released image holds

**Choice.** Option 2 of `dist/sdk/EMULATOR.md`, built cheaply: the auto-pair read is behind a cargo feature that only the emulator build switches on. The
emulator image is the same root with that one program swapped (no second full image build). The design note's recommended option 1 (a kernel-line switch in
every image) is not taken.
**Reason.** With option 1 every shipped machine carries code that pairs a computer with install, input and config rights and no person asked, guarded by one
boot-line word; anyone who can edit the boot line gets it. Code that is not in the image cannot be switched on. Options 3 and 4 need a person or a fragile
key-injection.
**Follow-up.** The feature and the auto-pair read (public key, scopes, one hour, read once at first boot from the emulator's own virtual disk); it also refuses
to act when the machine is not a virtual machine; `dev whoami` says `qemu`. A gate check that a release image's programs are built without the feature. The
emulator build is a named, separate file made by repacking. Then `iyakki sdk emulator` and the chat tool `sdk_test_run` (ask) can be written; the row leaves the
parked list.
**Risk.** One more file to build, sign and keep in step with the release; the repack from the same root keeps the drift small. The virtual-machine check is a
second guard only, not the wall.

### D-FABLE-10: F-SDK-7804 and F-SDK-5903b: what pinning a certificate means

**Choice.** A pin is the person's yes to one certificate fingerprint for one host and port. It is given on a hard-ask card that shows the fingerprint in words
and says the certificate is not checked by anybody else. It is given in one place only: the test step of the connection wizard (Git or Gitea) and the Remote
files app's own first-contact step. The Files app's place does not pin; it says the fingerprint and sends the person to that step. A pinned host whose
certificate changes is refused with both fingerprints shown; nothing is replaced by itself and the assistant cannot answer the card.
**Reason.** First-contact trust is a security decision of the person at the machine, so it gets the strongest ask and a single door. A pin that could be renewed
without a question would be no pin.
**Follow-up.** A port method for the pin on the Git keys port and the wizard step (F-SDK-7804 leaves PARKED for that part); the pin kept with the connection,
audited by host and fingerprint only; tests for wrong host, wrong port, changed certificate, Cancel. F-SDK-5903b keeps its two other parts (the host write path,
the server walk) and its pin part becomes "the place shows the fingerprint and the way to the step".
**Risk.** A server that renews a self-signed certificate often makes the person confirm often; that is the honest cost, and a real certificate removes it.

### D-FABLE-11: KI-7701 (row F-DOCTOR-03): the VPN warning

**Choice.** A saved profile that is stopped and switched off gives no warning. The doctor warns only when a profile is switched on and the tunnel is not
connected.
**Reason.** "A VPN is switched on" was false on that machine; a warning that is false teaches people to ignore the doctor.
**Follow-up.** The rule in the doctor reads the person's switch, not only the light of `iyakki-agent::vpn_mgr`; a test for each of: no profile, saved and off,
on and connected, on and not connected. Then one look at Settings, Network, VPN on a device with a saved, stopped profile, so page and doctor agree. Closes
KI-7701.
**Risk.** None of weight; a profile that is on and failing still warns.

### D-FABLE-12: F-BROX-29c: the secret for a passkey is typed in the core's card

**Choice.** The approval card of the core gets an optional secret field (additive API). What is typed there goes to the core only; the app, the page and the
model get yes or no.
**Reason.** Everything through the core, and a secret typed inside an app or a page can be read by it. One place to type a secret is also the only thing a person
can learn to recognise.
**Follow-up.** The additive card field with its tests (never drawn in a frame handed to an app, never in the audit, wiped after use), then user verification in
the passkey code can become true. The security key PIN protocol and the full engine part stay parked (they need a real key and the engine headers); the row is
split so the card part counts.
**Risk.** A card that asks for a password is what a fake card would imitate; the card must be drawn only by the core and look like nothing an app can draw.

### D-FABLE-13: F-FLEET-57c: the master's clock orders the host work log

**Choice.** The order and the shown time are the master's stamp at receipt. The host's own time is stored beside it and shown as "the host said". When the two
differ by more than a minute the entry carries a note.
**Reason.** One clock gives one order; hosts' clocks disagree, and a host should not be able to place its entry in the past.
**Follow-up.** The two fields in the ledger entry of F-FLEET-25 and the note; a test with a host whose clock is an hour off. The IDE view and the phone view
stay parked with their own reasons.
**Risk.** An entry that arrives late (a host that was offline) is ordered late; the host's own time beside it shows that.

### D-FABLE-14: F-FLEET-64: the role-based review policy

**Choice.** The policy is off by default and only an administrator of the master switches it on (hard ask). It can only add a check before the merge card; the
person still approves every merge. With the reviewer away the merge waits and the card says who is missing; nothing approves by itself after a time. An
administrator may override one merge with a hard ask that names the missing role, with an audit line.
**Reason.** A role never widens an action (D-ROLES-3, D-ROLES-4), and a rule that lapses when someone is away is not a rule.
**Follow-up.** The setting in the fleet's signed record, the check in the master before the merge card, the override; tests for each case. The row leaves PARKED.
**Risk.** A small fleet with one reviewer who is away stops merging until the administrator overrides; the override is logged for that reason.

### D-FABLE-15: F-SDK-9913b: keyless models in the TALES chooser and in Settings, Agents

**Choice.** Yes, in both places, as the same group "Try without a key" from the same core list, with the same cost words, the same consent before the first use
and the same limits. No new facet and no network from the app layer.
**Reason.** The group is already in Chat and the AI IDE; two choosers that hide it are an inconsistency, not a safeguard. The consent is what protects the
person, and it is the core's.
**Follow-up.** The two choosers read the group; a test per chooser that the consent is asked before the first message leaves. The row leaves PARKED.
**Risk.** A person may send text of a story or an agent's work to an outside service without having an account there; the consent sentence must say that the
text leaves the computer.

### D-FABLE-16: F-CLIENT-18: the stream names a rectangle

**Choice.** The focused region is a rectangle in screen coordinates (the caret when there is one, else the focused control), sent only when it changes.
**Reason.** A rectangle is all the client needs to zoom and tells it nothing about the app; a widget id would make the app's inner structure part of the client
protocol and would have to be kept compatible for good.
**Follow-up.** An additive message in the client session; the UI program fills it from the focus it already knows; a password field sends its rectangle like any
other field and nothing else. The row stays parked until after the beta as already decided (D-PARK-1210); only its open question is closed.
**Risk.** The rectangle of a caret moving while typing is a small timing signal on the line; it is inside the encrypted session.

### D-FABLE-17: F-QA-26c: espflash, 7zip and the cluster image digests

**Choice.** They do not become `none-vendor`. `legal/downloads.txt` already holds a fixed SHA-256 per file for `cli:espflash` and `cli:7zip`, checked at
download; calling them `none-vendor` would say less than is true. The manifest generator learns to list a `version` row that carries fixed digests, and the
cluster image digests are listed the same way.
**Reason.** Never weaken a pin on paper to fit a tool; change the tool. The signed manifest should cover every download that has a digest.
**Follow-up.** `dlmanifest gen` lists those rows; the manifest is made again on the build host and signed with the existing manifest key (never a new key), by
the person who holds that key. The test that ties the inventory to the code learns the case. The row leaves PARKED. 7zip keeps its licence note (LGPL with the
unRAR restriction): it is a download by the person's click only and is never shipped.
**Risk.** Signing needs the existing key, which this lane does not have and must not ask for; until the manifest is signed again the old one stays valid and
these items stay checked by their fixed digests in code.

## 4. Left with the person, on purpose

Not decided here, because each needs the owner's account, key, money, ears or hands, or is a DRM or vendor-login matter:

* F-BROW-101 and the "install this site" tiles for video services: the decryption module (DRM). The standing decision of 2026-11-18 (no module, no download)
  stays until the owner says otherwise.
* F-SDK-9910 (Google Drive place): the real run needs the owner's own Google developer values and sign-in.
* F-MOB-21 (iPhone client): an Apple developer account. F-BOOT-11 (a shim signed by Microsoft): a vendor account and certificate.
* F-SDK-16 (payments for apps): money. F-PDF-19c: the Adobe CMap data, if the owner wants it supplied.
* F-PKG-04 (an image with firmware files) and F-QA-06 / `docs/project/PIN-DECISIONS.md`: the standing decisions hold (no firmware in the release image, download
  by a click; nothing invented for a pin).
* F-SDK-447, F-SDK-764, F-NET-46, F-FLEET-23, F-FLEET-38: the owner's own runs on the devices (touch, hot push, call sound, two machines).
* F-SDK-34a and F-SDK-3506, F-SDK-7901 (the classic-tile flip): the owner's order of the flip (D-OWN-09).
* F-FLEET-30: the owner's answers to questions 1 and 2 of the fleet work design.

## 5. Order of work suggested

Security first, smallest first: D-FABLE-01 (8443), D-FABLE-04 (pairing from injected input), D-FABLE-06 (key over plain http), D-FABLE-02 (Delete asks),
D-FABLE-03 (redactor), then D-FABLE-05 (Linux app data folder, one guest run), D-FABLE-11, D-FABLE-08, D-FABLE-17, and the rest when a lane is free. Each is
written test first, and each lane records its decision id in the row notes it changes.
