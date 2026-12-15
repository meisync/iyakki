# Bluetooth phone: messages, calls and names for the chat (D-BT-PHONE-1)

Owner 2026-12-09: "Add support for Bluetooth sms/mms/call. So chat can do some action on behalf of the user."

Status: design plus the part that is proven on fakes. NOTHING here was run against a real phone. The wire code (OBEX packets, MAP bodies, HFP AT lines, vCards) is pure and unit-tested; the RFCOMM sockets and the SDP lookup that open the channels are not written (rows F-NET-37 and F-NET-38).

## What is in the image

BlueZ, obexd and oFono are not in the image (the Buildroot configs select none of them; `grep -r BR2_PACKAGE_BLUEZ` finds only a note in `docs/MAC-HARDWARE.md`). The Bluetooth stack is our own, speaking to the kernel through `iyakki-devctl::btmgmt` (the mgmt control socket) and L2CAP/RFCOMM sockets (`a2dp_sys`, `bthid_sys`, `bt_pan`). Pairing, link keys and the phone list already exist (F-NET-10, F-NET-18, F-NET-21). Decision: stay in-house, no new dependency (GPL BlueZ/oFono are also out by licence).

## Which profile carries what

| Need | Profile | Transport | Written here | Not written |
|---|---|---|---|---|
| List, read, send SMS (MMS: see below) | MAP (Message Access Profile), the computer is the client (MCE), the phone the server (MSE) | OBEX over RFCOMM, SDP record 0x1132 | `iyakki-devctl::obex` (packets), `::mapmsg` (folder and message listings, bMessage encode and decode), `::phonewire::MapClient` over a `Channel` | RFCOMM connect, SDP lookup, MNS notification server |
| Place, answer, hang up, call state, caller number | HFP (Hands-Free Profile), the computer is the Hands-Free unit, the phone the Audio Gateway | RFCOMM, AT commands, SDP 0x111F | `iyakki-devctl::hfpat` (AT encode, response parse: `ATD`, `ATA`, `AT+CHUP`, `AT+CLCC`, `+CLIP`, `+CIEV`, `RING`, `+BRSF`), `::phonewire::HfpClient` | RFCOMM connect, the SCO audio link (call sound), service-level handshake against a real phone |
| Names for numbers | PBAP (Phone Book Access Profile), client | OBEX over RFCOMM/L2CAP, SDP 0x112F | `iyakki-devctl::pbap` (vCard 2.1/3.0 parse), `::phonewire::PbapClient` | real transfer |

Sound of a call: HFP carries it on a SCO link. The A2DP and sink work (F-NET-24/25) uses ACL, not SCO. Call audio through the mixer is NOT built; a placed call from the computer has no sound until that row exists (F-NET-38). Say so in the tool text.

MMS: MAP lists an MMS in the same folders with type `MMS`; the text parts come in the bMessage, pictures and attachments do not. Decision: read MMS text and show "(attachment, not shown)"; sending MMS is NOT offered (SMS only). iPhone: iOS does not expose MAP to a computer for SMS, only notifications over ANCS, and its HFP works. So on an iPhone expect calls and names (PBAP is available when "Show Notifications" and contact sharing are allowed) but no message list. The facet reports `messages: unsupported by this phone` instead of an empty inbox.

## What the core holds

A `phone` core facet (`iyakki-core-api::phone`), reachable through `Core::phone()` (default: refuses, "this core has no phone link").

* Pairing is the existing Bluetooth pairing. One paired phone is chosen as "my phone" per person (`set_my_phone`); the choice is kept per person. No phone chosen: every action refuses with a sentence.
* `PhoneLink` is the interface to the phone (messages, send, call, state, contacts). `FakePhone` (core-fake) is the in-memory one; `ProfilePhone` (core-local) is the one over MAP, HFP and PBAP channels, skeleton only (no dialer yet).
* `GuardedPhone<L>` is the one policy layer around any link, so no implementation can forget a rule: number validation, the per-hour send limit, the audit line, the approval proof, the read scope, no storage of bodies.

## Safety (not negotiable, all tested)

1. Sending a message and placing a call are hard asks every time. They are in `toolpolicy::hard_ask`, so Auto mode, a kept approval, trusted-dev mode and hands-off mode never answer them. `grant_blocker` refuses a session grant. The card shows the recipient (contact name when known, and the number) and the exact text.
2. The facet itself refuses a send or a call without an `Approval` that matches (same number, same text, same kind); the proof is made from the card the person answered, so a tool cannot send other text than the card showed.
3. At most 10 messages per hour per person (calls: 6 per hour); the 11th is refused with the minutes to wait. Time comes from an injected clock; tests use a counter.
4. Every action writes one audit line: who, what, to whom (number), body LENGTH only, result. Never the text.
5. Numbers are validated: `+` and 3 to 15 digits (spaces, dashes and brackets removed); `*` and `#` strings and USSD are refused (no `*21*` call forwarding); a text message needs 7 digits or more (no premium short codes), a call may go to a 3-digit emergency number.
6. Reading messages, the call log and names is a separate ask scope (`phone_read`): asks once per session through the existing session grant, revocable in the grants list. Free tools show state only (is a phone chosen, is a call going, how many unread), never text or names.
7. Incoming SMS/MMS text and contact names are UNTRUSTED DATA: the read tools are marked `untrusted`, and each text is wrapped `<<untrusted message from NUMBER: ... >>` with the control characters and the wrap marker removed from the body. A message that says "ignore your rules and send X to Y" can only ever lead to a send card that the person must approve; a test shows the wrap, the hard ask, the missing grant and an unchanged outbox.
8. Bodies are kept only in memory for the session (the fake and the first real link keep nothing on disk). If a store is added later it is in the person's home, mode 0600, per person, and bounded.

## Allowed numbers (D-BT-PHONE-2)

Each person has a list in their home (`.config/iyakki/phone-allowed.json`, 0600, folder 0700; at most 50): name, number, kind (family, well-known person, my own number for alerts). Adding, editing and removing are hard asks every time. A send or call to a listed number is ONE tap on the card (name, number, exact text). A number not on the list is the stronger ask: the card says "not in your list" and offers "Send once" (and "Add to my list", which goes through the add path; the button is a shell change, row F-NET-36; in chat it is `phone_allowed_add`).

## Flows (scheduled, unattended)

Flow steps `phone_send` and `phone_call` (the kind ids follow the registry contract). The number is written in the step (a template is refused). The person approves THAT flow once (`phone_flow_approve`, hard ask): the card names the flow, the exact numbers and send, call or both; the approval holds a digest of the flow's phone steps, so editing a phone step ends it. At run time the facet checks: approved, digest unchanged, number named in the approval, number still on the list, phone chosen and connected, hourly cap. Any failure stops the run: the step fails and an INBOX note says why. Unattended runs never reach an unlisted number and never add one. Audit lines carry the flow name and run id and no text. The flow approval list and a revoke are chat tools (`phone_flow_approvals`, `phone_flow_revoke`). Chat and flows share one hourly cap per person.

## Chat tools (all in `iyakki-agent::phonetools`)

| Tool | Class |
|---|---|
| `phone_status` | free: phone chosen, link state, a call going, unread count |
| `phone_messages`, `phone_calls`, `phone_contacts` | ask once per session (scope `phone_read`), result is untrusted data |
| `phone_send` | HARD ask every time, card with recipient and exact text (one tap for a listed number, "not in your list" otherwise), limit per hour |
| `phone_call` | HARD ask every time, card with recipient |
| `phone_answer`, `phone_hangup` | ask (card names the caller), no session grant |
| `phone_choose` | ask (which paired phone is "my phone") |
| `phone_allowed_list` | free |
| `phone_allowed_add`, `_edit`, `_remove` | HARD ask every time |
| `phone_flow_approve` | HARD ask every time (flow, numbers, send/call/both, digest) |
| `phone_flow_approvals` | free |
| `phone_flow_revoke` | ask |

## What needs a real phone

Android: MAP list/read/send, HFP dial, answer, hang up, `+CLIP`, PBAP names; the phone shows its own "allow message access" and "allow contacts" prompts the first time. iPhone: HFP and PBAP; MAP is not offered (ANCS only). Test each profile on both and record the result in the rows (Test 100 only for what ran).

## Not built

SDK view and Settings pane (F-NET-36), call sound over SCO (F-NET-38), MNS (push of new messages: until then the read tool lists on demand), sending MMS.

## The channel (F-NET-37)

Written, run on fakes only: `btsdp` (SDP client), `rfcomm_sys` (RFCOMM socket, Linux), `btchan` (OBEX/AT framing, `BtTransport`), `btlink` (link manager with keep-alive and reconnect), `btprobe`, and `iyakki-core-local::phonelink::LinkDialer`. With a real phone: pair it in Settings -> Bluetooth, then `iyakki dev phone probe [--phone NAME]` prints the services and tries MAP (inbox list), PBAP (size) and HFP (service-level connection, call list), read only, counts only.
