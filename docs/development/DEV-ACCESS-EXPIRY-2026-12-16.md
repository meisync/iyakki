# Why a paired developer computer loses access over time (2026-12-16)

Owner report: after a few hours or a day a test computer is not reachable (dev port closed or our key refused). It is reachable again only after the person at the machine clicks "Grant all diagnostic scopes" and switches the Trusted dev computer off and on.

Read from: `crates/iyakki-agent/src/devmode/{mod,trusted,restartgrant,grants,auth}.rs`, `crates/iyakki-fw/src/devrules.rs`, `crates/iyakki-remote/src/{devserver,devfw}.rs`, the Settings pages. Bug entry: KI-28700 (cause 1), KI-28701 (cause 2), KI-28702 (no trail). Test: `devmode::tests_devkeep`.

## Every expiry

| What | Default | Set by | What it closes | What the person sees | Should Keep / Trusted stop it? |
|---|---|---|---|---|---|
| Developer mode switch-off (`State.until`) | hours chosen at switch-on, 4 h when a kept grant ends (`FALLBACK_AUTO_OFF_HOURS`), at most 30 days | `enable(hours)`, `trusted_timer_back`, `restart_restore_timer` | the listener, every grant, ssh, firewall rules (all of `shell_forget_all`) | top bar "DEV", status text "switches off in N h"; doctor warns in the last hour | Yes: a kept restart grant or kept trust clears it. Already so, except the sign-out path of cause 1 |
| Trusted dev computer, Kept | none | Settings switch, chat tool | nothing by time | `TRUSTED COMPUTER name` in the bar | It ended at SIGN-OUT (cause 1). Now it does not |
| Trusted dev computer, 4 h / 12 h | the hours chosen | Settings, chat tool | the auto-answers (approvals ask again) | bar goes back to `SHELL ACCESS ... until`; doctor now warns in the last hour (`dev-trust-ending`) | No: a timed switch is a timed switch |
| Trusted via the OS DEV pairing: session / 4h / forever | forever | Pair panel | session ends at sign-out; 4h by time; forever never | bar shows `(forever)` | forever: yes already |
| Restart grant | lasts with developer mode | restart_grant | restart/off without a card | list on Developer mode page | persist (Keep) survives the timer; unticking or losing `power` ends it, by hand only |
| Shell grant (manual card) | 10 minutes, at most `MAX_MINUTES` 720 | the person answers a card | one shell | `SHELL ACCESS by name` ("granted until ..." on the MacBook Pro) | Trusted answers the card by itself and grants 10 min each time; this is normal |
| Automatic shell approval | `AUTO_DEFAULT_HOURS` 8 | "approve and keep approving" | automatic answer of shell cards | listed on the page | Trusted replaces it; not touched |
| Pairing code | 5 minutes, 5 tries (`PAIR_SECS`) | Pair a computer | the code | code card | no |
| Firewall rule "allow to pair" | 10 minutes | Allow a computer | local network on the dev port | hint on the page | no |
| Firewall rule per paired computer | with `State.until`, else one day renewed every 2 s tick | `devfw::tick` | TCP on the dev port from ONE address (the last the key connected from) | Firewall page, doctor `firewall-dev-port` | Rule time follows the switch-off time: fine. The ADDRESS is the problem (cause 2) |
| Request signature clock window | 120 s (`SKEW_SECS`) | auth | any request when the two clocks differ | 401 "clock is more than two minutes away" | cannot be waived: it protects against replay. Now logged with the word `clock` |
| Key `last_used` | no expiry, only a timestamp (at most once a minute) | touch_key | nothing | list | nothing to stop |
| Key scopes | none | person only | n/a | list | nothing removes scopes by itself (only revoke, scope off, `Grant all diagnostic scopes` adds) |
| Unclean ends | none | n/a | A restart keeps state (files on the data volume), `fw_start_reset` only drops a pending pairing request | n/a | n/a |

Not a path (checked): the sessions of a listener are not closed by suspend; `note_key_addr` records only private addresses; nothing deletes `keys.json` except `revoke`, pairing again under the same name, and `remove_pairing`.

## Causes of the owner's case

1. PROVEN in code and in a unit test (KI-28700): the Settings switch "Trusted dev computer" with Keep stored a grant that did not survive sign-out. `trusted_end_at_sign_out` ended it when the person signed out, and `trusted_timer_back` then put the 4 h switch-off time back on developer mode. About 4 h later `is_on` switched developer mode off by timer: listener closed, firewall rules removed, every grant and the trusted file deleted by `shell_forget_all`. The top bar then showed the plain `SHELL ACCESS ... 10 minutes` of an ordinary card. To get the computer back, the person had to switch developer mode on and tick Trusted again (which clears the timer). "Grant all diagnostic scopes" does not touch the timer (its own comment says so); it is not part of the cure, it only looks so. Matches "after a few hours or a day": sign-out in the evening, port closed during the night. Fixed: a Kept trust now carries `kept` (sign-out, restart, timer do not end it). Warning text changed to say so.
2. PROVEN in code, test (KI-28701): the firewall rule allows ONE address, the last one the key connected from. When the client gets another address by DHCP the device silently drops its packets (looks like a closed port) and no connection can ever teach the device the new address. Fixed for kept trusted computers: the whole /24 of their last address is allowed (only a paired key can act from it; public addresses never). Other paired computers keep the narrow rule (opt-in "network wide" still exists). The client side already finds a moved DEVICE by key (`reach_by_key`, mDNS `fp=` announcement) when its saved address is stale; nothing was added there. The KV260's .111 to .109 move is that case; `dev` on the owner's computer did find it again through the announcement when mDNS reached it. Unproven whether the KV260 failure was the firewall or a stale address in the client config.
3. UNPROVEN: a device with no real-time clock (KV260) sets a switch-off time with the 1970 clock and the time server later jumps it forward; developer mode then ends at once, or requests fail the 120 s window. `note_clock_step` now records every step of 2 minutes or more.
4. UNPROVEN: a firewall change waiting for the person's "Keep" blocks the renewal of the rule (`sync` returns early while pending). The rule has a day of margin, so only a stuck pending change of more than twelve hours matters.
5. UNPROVEN: a Lenovo core live swap that hangs the screen keeps the old process; nothing in developer mode expiry is involved. The new boot line (`devmode.boot`) shows the state at each start.

## The audit trail (owner addition 2026-12-16)

It already existed: `activity.log` of developer mode (persistent on the data volume, two files of at most 512 KB, values cut to 300 characters, shown in Settings > Developer mode > Activity log). It missed the lines that matter for this bug, so it was extended, not duplicated. Lines whose action starts with `devmode.` form the "access log":

| Event | Action |
|---|---|
| on / off, with the time it is due | `devmode.on`, `devmode.off` (by hand, or "by its timer ... until T") |
| port opened / closed and why | `devmode.port.open`, `devmode.port.closed` |
| every start of the process | `devmode.boot` (on/off, until, keys, grants, clock) |
| clock stepped 2 min or more | `devmode.clock.step` |
| firewall rule added / removed / failed | `devmode.firewall.allow`, `.removed`, `.failed` (copied from the system audit) |
| a computer connects from a new address | `devmode.addr.changed` (name, old and new address, never the key) |
| grants (shell, restart, trusted, patch, kube), given, ended, expired | `devmode.trusted.on/off/expired`, `devmode.restart.*`, `dev.shell.*` as before |
| keys and scopes | `devmode.pair`, `devmode.revoke`, `devmode.scope.grant/revoke` (also "Grant all diagnostic scopes") |
| pairing window | `devmode.pair.open`, `devmode.pair` (refused, wrong code) |
| refused connection | `devmode.auth` with the reason word first: `unknown-key`, `clock`, `bad-signature`, `replay`, `unsigned`; `devmode.refused` for an account that is gone |

Reading it:
* On the machine: Settings > Developer mode > Activity log (works whatever the port does).
* From a paired computer that can still connect: `iyakki dev access-log [--n 200]` (scope `debug`).
* When the port is closed: the person at the machine opens the Activity log, or, if ssh was opened for an OS DEV computer, ssh in and read `<data>/devmode/activity.log` (one JSON line each).

What the owner should send next time a machine is unreachable: the newest 40 lines of the Activity log from the machine (a photo of the screen is enough), the time it was last reachable, and whether anyone signed out or the machine slept. The line `devmode.off ... by its timer` or `devmode.port.closed` names the cause; `devmode.addr.changed` names an address move.

## What needs a build and a device run

The fixes are unit-tested only (Test 50). Showing the expiry not firing in the QEMU gate image needs a build of core with this lane (the gate image has the old code); ask for it.
