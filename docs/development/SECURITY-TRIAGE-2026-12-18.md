# Security triage, 2026-12-18 (lane threat)

Scope: every open entry of KNOWN-ISSUES.md at head 25f06bbc2 of the merge line that is a security or privacy problem, and a review of the code merged on 2026-12-18
(`git diff cb27b69cd..HEAD` and `4e7f85f42..cb27b69cd` over `crates` and `dist`). Read-mostly; the small safe fixes are in this branch, the design decisions are
listed for the lead. No device was touched and no secret was printed or found in the diffs.

## 1. Open security and privacy entries, ranked

Ranking: A = a person on the network or a web page could use it now; B = needs local access, a paired computer or a running program on the machine; C = hardening
only (the control exists, a layer or a proof is missing). "Size" is the fix in working days of one lane.

### A. Reachable now

| Rank | Entry | What | Closes by | Size |
|---|---|---|---|---|
| A1 | KI-3987 (LIMIT, F-WEB-14) | A fresh install keeps the firewall preset `Remote desktop / web mode` on, so TCP 8443 is open to the local networks (to anyone on a cloud machine) even while Remote access is off; with a boot or adopt front end it answers (KI-3964) | Owner decision: open the port only while the front end listens (the switch's `webrule` already does it for the switch), or keep the preset and name it on the first-run screen | S: code for the first option is small (the rule exists); decision first |
| A2 | KI-3938 (UNPROVEN, F-SDK-9920, F-VAULT-20) | Claude Code and Copilot sign-ins sit in plain files in the home folder (mode 600); any program running as that account or anyone who copies the data partition reads them. Seen again on the Lenovo 2026-12-15: the migration has not run there | The migration into the vault is written and tested with fakes; needs a real login, restart, locked-vault and logout run on two machines plus the person's yes on the migration card | M: two hardware sessions, vendor-side revoke on sign-out still open |
| A3 | KI-3980 (UNPROVEN, F-SYS-03) | Setuid busybox, empty root password, baked SSH key (RC3). Fixed in the lean image pipeline by `harden-root.sh`; NOT wired into the Pi 5, KV260 and full Buildroot builders | Call `harden-root.sh` from `make-pi-image.sh`, `repack-kv260-image.sh` and the Buildroot `post-build.sh`; guest check that `su -c id` as `nobody` fails and the key file is absent | S: three one-line calls and one guest check each (ARM boards are out of scope for beta.1, so only the x86 Buildroot path matters for the beta) |
| A4 | KI-3999 (BUG, F-SDK-391) | Firewall, Outgoing and Advanced: Delete removes the selected rule with no question | A confirm card. The change only edits a draft that is applied with `y` and has Keep/Revert, so the harm is limited. About 8 existing tests press `d` and expect the rule gone; they need `Yes, remove` added | S, deliberately not done here (touches the firewall tests, the owner may prefer an undo line instead of a card) |

### B. Needs local access, a paired computer or a program on the machine

| Rank | Entry | What | Closes by | Size |
|---|---|---|---|---|
| B1 | KI-3988 (LIMIT) | The core (PID 1) and `iyakki-ui` both run as root; a bug in the UI program is root on the machine | Run `iyakki-ui` as its own user with the device nodes it needs (UI/core split step) | L: design |
| B2 | KI-16411 (LIMIT, F-BROW-106) | The browser engine's own process sandbox is off on every image; a broken renderer has the rights of the account | A decision and a build with WebKit's bubblewrap sandbox or an own namespace sandbox | L |
| B3 | KI-9701 (BUG, F-SDK-390) | `dev input text` typed with no text field focused was read as the page's letter shortcuts and opened the pairing window with no card (dev computer is trusted; window closes in ten minutes, nothing pairs by itself) | `dev input text` refuses when `dev state` shows no focused field, or the pairing shortcut asks | S-M: touches the dev client and the page key map; needs a real run |
| B4 | KI-27800 (BUG, F-CORE-10) | A remote `vault.unlock` raises a consent question that no screen shows, so it can never be answered (it expires after 5 minutes). It fails closed: a security-neutral usability bug, but the "ask the person at the machine" promise is not kept | Show `consent.pending` as a card on Home and in the shell badge | M |
| B5 | KI-6300 (UNPROVEN, F-UPD-39) | The administrator check of `components_apply`, `components_set_channel`, `components_github_set` is in the UI-socket gate, not inside the facet; code in the core process that holds the facet can call it with any user name | Give the facet an accounts handle, or prove no other path calls it | M |
| B6 | KI-6302 (LIMIT, F-NET-34) | Other files in `~/.config/iyakki` are still writable by the agent's file tools | Review every file the core keeps there; deny rule or move for each that decides what the machine may do | M |
| B7 | KI-105 (BUG, F-BACKUP-01) | An unencrypted backup's account name is only a claim; a planted file could carry skills or settings (the restore card names file and areas and always asks) | A per-account key from the vault authenticates unencrypted backups; wipe the passphrase buffer | M |
| B8 | KI-1043 (LIMIT) | The flow assistant's redactor skips run inputs of 3 bytes or fewer, so they reach the model and the audit log unredacted | Owner decision on the threshold (3 characters or only inputs marked secret) and a test | S after the decision |
| B9 | KI-4320 (BUG) | A Linux app does not get its own folder as `/` (`spawn_in_ns`, `RealNs`) | Read the entry for the plan | M |

### C. Hardening and proof only

KI-6095 (the nesting-depth guard still missing at the minor doors: remote `/modes`, sign-in posts, frame submit, chat tool arguments from remote peers; about 600 local
file parsers), KI-6301 (FTPS share hardening run only over loopback), KI-8480 and KI-8481 (Dropbear for an OS DEV pairing: fakes only), KI-643 (the firewall does not
apply the tenant's egress policy), KI-644 (namespace sandbox in a pod, fake cluster only), KI-004 and KI-041 (private registry closed to the network and the firewall
never checked on a device with k3s up), KI-043 (data volume as a whole not encrypted; the browser front end's self-signed certificate has had no outside review),
KI-3989 (the second-guest scan from a public source address was not run), KI-5526 (the Ask the computer card never seen on a real screen), KI-16203 and KI-9140
(outgoing rules by host name act on resolved addresses), KI-16204 (the relay has no audit sink), KI-6360 (the builder pod image lacks `sshd` and `zstd`, so 13 tests fail on
purpose), KI-7802 (the audit log is flooded by `tls.group` lines so a minute-old line is gone; an audit-quality issue), KI-3975 (the vault CLI cannot make the first scope).

Advisories: `dist/release/advisory-ignores.txt` holds dated ignores (unmaintained crates and the optional polars feature of the window host program, in no image). They
were last renewed 2026-12-09 and expire after 30 days, so they must be re-read by 2027-01-08. KI-42302 (wasmtime RUSTSEC-2026-0691/0692/0693) is fixed in code by the
51.0.2 update (lock files only).

### Top ten (what to do first)

1. KI-3987 (decide the 8443 default)  2. KI-3938 (credential files in the home folder)  3. KI-3980 (call `harden-root.sh` from the other builders)  4. KI-9701 (dev input
text opens the pairing window)  5. KI-27800 (unlock question nobody sees)  6. KI-6300 (administrator check inside the facet)  7. KI-6302 (`~/.config/iyakki` writable by the agent)
8. KI-105 (backups carry no authentication)  9. KI-3999 (Delete without a question)  10. KI-3988 (UI program runs as root).
New findings of this triage (fixed in code, see section 3): KI-42500, KI-42502; open: KI-42501.

## 2. Review of the code merged on 2026-12-18

| Change | Verdict |
|---|---|
| Remove card of an installed app (`crates/iyakki-apps/src/apps/tile.rs`, `remove_card_for`, fix411 KI-40400/40401) | Not weakened. The card now tells a person without `manage_skills` up front and offers no Remove. That is a display choice only: the check that counts is in the core (`Store::remove` at `lifecycle.rs:465`: `Scope::Shared if !actor.can_shared` refuses; `remove_installed` runs it before any data folder is deleted, and `remove_item` deletes data only after it returned Ok). A person who bypasses the card still gets "Only operators and administrators can change what is installed for everyone". With data deleted for a shared app the card now warns that every person's saved copy goes (KI-40400). No issue. |
| Undeclared host refusal (`crates/iyakki-agent/src/store/tile.rs`, KI-40402) | The page engine's host hook now returns true for an undeclared host so the refusal comes from `TileFetch` (names the app). Safe because every network route of the page engine (`FetchModule`, `EsmModule`, script prefetch, layout, redirect hops) goes through the `Fetch` that is `TileFetch`, and the engine has no raw socket. A declared host that the account's policy blocks still returns false. Redirects are followed by the loader, one hop at a time, each judged again. I added a test that names the routes (KI-42502). One caveat: the refusal list (`refused`) is capped at 50 and holds host names the page chose; it is shown in the info panel, so it must stay text (it is). |
| Dev client `--n` flag (`devmode/cli.rs`, KI-41700) | The flag was added to the list of options that take a value; `--n` now consumes its value instead of leaving it as a stray argument. No permission path changed. No issue. |
| Store probe fingerprint (`store_sdk.rs`, KI-41200) | The fingerprint is shown as the store groups it (whitespace removed before regrouping in fours). It is what the person compares aloud; the test pins both forms. A fingerprint that is regrouped wrongly would mislead a trust check, so the test is a security guard: good. |
| Cluster page registry blocker (`settings_adapters/cluster.rs`, KI-41000) | Wording and order only (the blocker for a missing registry is raised first). No issue. |
| Tool pick refusal (`iyakki-core-api/src/assistant.rs`, KI-40700) | Message text only; the 64-character bound is unchanged. |
| Chat title (`iyakki-app-chat`, KI-40602) | Whitespace joined in titles; titles are text, no markup. No issue. |
| wasmtime 51.0.1 to 51.0.2, other lock updates (`Cargo.lock`, `crates/iyakki-gui/Cargo.lock`) | Patch release that carries the fix for RUSTSEC-2026-0691/0692/0693; cranelift 0.138.1 to 0.138.2, `windows-sys 0.59 to 0.52` in the window's lock only (Windows target, not in an image). `cargo deny advisories` reported 0 problems on the lane. Good. |
| `alpha-check.sh`, `env.sh`, `test-target-dir.sh` (KI-42303) | The gate takes its binaries from `CARGO_TARGET_DIR` when set. Hardening note: a shared target folder that other accounts can write is a place to plant a binary the gate then runs; the folder is the owner's build disk, so this is accepted, but the gate should say which folder it used (it prints the paths of the binaries). |
| Secrets in logs, notes and rows | A search of every added line since 4e7f85f42 for passwords, tokens, keys, long base64 or hex strings found none. Real run notes name test computers by device name and, before this lane, by private address and build login (KI-42500, fixed). |

## 3. What this lane fixed

* KI-42500: the build account login beside a build host address, a developer computer name (and the namespace made from it) and a home path were in public files
  (FEATURES.md 19 rows, KNOWN-ISSUES.md, the limits table, 8 run notes, one test script); the private LAN addresses of test computers were in 31 notes. Replaced by
  placeholders and the documentation range 192.0.2.x. Test first: `dist/autotest/tests/test_no_account_names_in_repo.py` (two tests) failed on the old tree and passes
  now; it is a gate guard because `python3 -m unittest discover -s dist/autotest/tests` runs it. History still holds the old text (the history audit before the switch to
  GitHub as primary decides about that).
* KI-42502: a guard test for the routes of an undeclared host (passes at once, honestly a characterization test).
* Not fixed, recorded: KI-42501 (private subnet used as an example in test fixtures; the finder tests spell the same address in expectations, so it is a coordinated edit).

Left for the lead: A1 (owner decision), A2 (hardware sessions), A3 (three builder calls, ARM out of scope for beta.1), A4, B3 and B8 (small after a decision), everything in B and C.
