# Parked items for the owner's review (2026-12-03, after 4pm)

Every row here is parked on a decision, a design sign-off, or something only the owner can supply. Park never means deprecate. The 23 parked SDK rows hold **2.27 points** of the SDK Impl number (today 94.7%): answering them is worth more than any lane can write.

How to read it: "My pick" is what I would do if it were mine. "Points" is how far the SDK Impl number moves when the row reaches 100 (one row = 100/727 = 0.14 points per 100 Impl).

## A. Delete the old tile (a yes per tile, about 0.9 points together)

The SDK version exists for each. A yes means: flip the default to the SDK version if it is not already, delete the old crate and its adapter, keep the chat tools. Nothing is lost that the SDK version lacks, except where a row says so.

| Row | Old tile | My pick | Points |
|---|---|---|---|
| F-SDK-8702 | Radio | Yes, after you have looked at the SDK Radio on a real screen once | 0.14 |
| F-SDK-330, F-SDK-7901 | RUNS | Yes after F-SDK-331 (the Jobs strip) is accepted; two rows, one deletion | 0.28 |
| F-SDK-3506 | CHAT | Yes once the new Chat header (checkboxes, Model chip) has been seen on the Lenovo | 0.14 |
| F-SDK-7909 | FIREWALL | Yes | 0.14 |
| F-SDK-7703 | LEARN and VOICE | DONE 2026-12-04 (lane alpha.14/lane-learn-voice): the older tiles are deleted; the gaps left are named in the row | 0.14 |
| F-SDK-2701 | HOST FILES (old dialog) | Yes after one look on a real screen | 0.01 |

## B. Design sign-offs (I write it once you say go)

| Row | Question | My pick | Points |
|---|---|---|---|
| F-SDK-962 | LINUX WINDOW as a tile: bounded design for the frame and key path | Approve a design page first (I draft it, you read it), build after | 0.14 |
| F-SDK-9900 | The connector app's file door (folder picker, drop) | Design row first, small: one folder at a time, always asks | 0.14 |
| F-SDK-9904 | Which files an SDK app owns (home or its own folder) | Its own folder by default; home only with a named permission | 0.06 |
| F-SDK-1801 | Window-mode host session for a desktop dev machine | Park until the desktop window run; no decision needed now | 0.14 |
| F-SDK-7495 | About 20 screens need a key decision each (what Tab does today) | I list the 20 with today's behaviour; you tick "keep" or "change" | 0.06 |

## C. Things only you can give or decide

| Row | What is needed | My pick | Points |
|---|---|---|---|
| F-SDK-6600 | Jetson Nano: board revision, firmware version, a serial adapter | Parked again; you said later | 0.14 |
| F-SDK-5801 | Which image variant ships by default to Mac mini 2018, Lenovo, HP, MacBooks | One x86_64 image (already your 2026-10-27 decision): confirm it | 0.08 |
| F-SDK-2461 | A person reads the BCM4345C0 licence before the Pi Bluetooth pack ships | You read it, or "do not ship the pack" | 0.01 |
| F-SDK-5950 | Copilot cloud agent route: private mirror repo, Claude model choice, plan limits | Skip for beta; park | 0.06 |
| F-SDK-9910 | Vendor drive connectors: provider registrations, first provider, a real account | Start with one (Google Drive) when you create the app registration | 0.14 |
| F-SDK-6601 | QEMU and KVM as a product feature | After beta | 0.14 |

## D. Policy

| Row | Question | My pick | Points |
|---|---|---|---|
| F-SDK-1751 | May a person type a password into a posted form in the frame (mode 1)? | No for passwords: the form route stays for non-secret forms; passwords go through the vault card | 0.11 |
| F-SDK-6006, F-SDK-8301 | The microphone in the browser tile (Dictate): allow? | Yes with a per-use card and the camera-style indicator | 0.14 + 0.06 |
| F-SDK-7503 | Does the older, non-SDK Developer page get a summary? | No: the SDK page has it; retire the old page with the Settings default flip | 0.03 |
| F-SDK-34 | Order of migrating the other old apps | After the deletions in section A | 0.00 |

## E. Decisions that came up today (not parked rows, but waiting)

1. **A per-session free-model pick in the classic chat run** (F-SDK-9914): needs a new field on the run request, a wire change. My pick: yes, additive and optional. Unlocks the last 5 points of that row.
2. **Opening a dialog's link through the core** (F-SDK-3904): a new open-address core call with an approval card per use, plus a shell hook. My pick: yes; security-reviewed, additive. Worth 0.03 and closes a real gap (a link in a dialog does nothing today).
3. **Tapping a smart-agent row in the model picker**: today it picks the agent, so a touch user reaches its models only by typing in the search or the Right key. My pick: a tap folds and unfolds, a separate "Use this agent" button picks it.
4. **Trusted dev computer**: your one-tap rule stays, nothing changes. Recorded as parked, not deprecated.
5. **Revoke the Finnhub key** in your Finnhub account (it is in old history of `release/alpha.6`; the file is emptied).
6. **Press Cancel on the Lenovo's Power menu** (it is still open from my blind typing; a paired computer cannot close it).
7. **Real sign-in checks** (optional): a Claude or Copilot login on a test machine for the vault flow, and one real call to each keyless service after you have read their terms.

## What the lanes can still do today without any of this

About 1 more point at most (the remaining Settings tools, the K8S switcher page, the AI IDE feature map, the Jobs docs). Beyond that the number moves only with section A to D answers or with hardware.
