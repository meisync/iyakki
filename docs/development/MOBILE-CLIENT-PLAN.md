# Mobile client: plan, decisions and what is built (2026-12-06)

**For:** the owner and whoever builds the next slice. **You will get:** the platform decision, the architecture, pairing by QR code, the security rules, the two ways to reach an instance, how the clipboard and the radio travel, the test plan, and an honest list of what exists today. **Status:** EXPERIMENTAL, like the whole client family. A debug-signed Android package exists and passed its checks on an emulator; **nothing has run on a real phone**, and the instance side of the new parts (the signed offer, the network clipboard, the radio stream) is not wired.

Owner request (2026-12-06): build `iyakki-mobile-client`, in this order: (1) the AI IDE on the phone (chat, agents, workspaces of an instance, with the background workspaces and the fleet Board), (2) a QR generator and scanner (pairing, and moving data between phone and instance), (3) the clipboard, two way, (4) the radio playing on the phone. Two ways to an instance: through the VPN to home and on to any of the person's instances, or directly to one. Owner update the same day: **Android package first** ("if it can generate apk, i can copy to android and test"), iPhone later, keep the plan platform-neutral.

Read with: [CLIENT-SPLIT-DESIGN.md](CLIENT-SPLIT-DESIGN.md) (the client family, the session endpoint, the security rules in section 7 and 7b), [CONNECTOR-APP-PLAN.md](CONNECTOR-APP-PLAN.md) (small program plus the installed browser), [REMOTE-CLIENT-MODES-PLAN.md](REMOTE-CLIENT-MODES-PLAN.md), [VPN-CONNECTOR-PLAN.md](VPN-CONNECTOR-PLAN.md), [FLEET-WORK-DESIGN.md](FLEET-WORK-DESIGN.md), [MULTI-MACHINE-SWITCH-PLAN.md](MULTI-MACHINE-SWITCH-PLAN.md). Decisions are logged in [ALPHA-8-DECISIONS.md](ALPHA-8-DECISIONS.md) as D-MOBILE-01 to D-MOBILE-06.

## 1. What exists today, in one table

| Piece | Where | State |
|---|---|---|
| QR symbols made and read, in-house | `crates/iyakki-qr` (existed: F-EXTA-08, 14, 15) | reused, not rebuilt; one change: the reader asks no clock on wasm32 |
| Wire formats and pure rules: clipboard, radio frames, VPN or direct, QR parts | `crates/iyakki-mobile-proto` (new, std only, no dependency) | written test first, 37 tests |
| Pairing: the signed offer, the book of open offers, the reader of today's client link | `crates/iyakki-mobile-pair` (new; sha2 and ed25519-dalek, both already in the tree) | written test first, 20 tests |
| The same rules for a web view | `crates/iyakki-mobile-wasm` (new; a 206 KB WebAssembly module, no wasm-bindgen, no imports) | 6 tests natively, and a check of the built module in node |
| The app's own page | `dist/mobile/app/` (HTML, CSS, JavaScript, no library) | scan, pair, connect, make a QR code |
| The Android shell | `dist/mobile/android/` (one Java file, no library beside the platform, no Google Play services) | two web views kept apart, certificate pinning |
| Build | `dist/mobile/build-core.sh`, `build-apk.sh`, `check-core.mjs` | a 111 KB debug-signed APK |
| Test on a device | `dist/mobile/emutest.mjs` | 21 checks pass on an Android 14 emulator against a pretend instance |

Not built: everything on the instance side that is new (showing a signed offer, the network clipboard, the radio stream, a phone layout of the AI IDE, a WireGuard listener at home), an in-app VPN, iOS. Each is a planned row (section 10).

## 2. Platform decision (D-MOBILE-01, D-MOBILE-02)

**Decided: a web-technology client with a shared Rust core, inside a thin native shell per platform; Android first.**

* The instance already serves its own client page (`/connect`, the engine as WebAssembly, F-CLIENT-01). A phone shows that page, so the AI IDE on the phone is the instance's own code at the instance's own version, and there is no second UI to keep in step.
* What a page cannot do safely or at all goes into a small shell: accept the instance's own certificate only when it is the pinned one, keep the page of an instance away from the phone's clipboard and storage, look at an address before connecting, and later hold a VPN tunnel and a device key in the phone's key store.
* What must be the same on every platform is Rust: the QR reader and writer, the offer check, the clipboard rules, the radio frames, the choice of the way. It is one module (`iyakki-mobile-wasm`) that any web view or browser loads; a native shell could link the same crates directly.

Why not the alternatives:

| Alternative | Why not (now) |
|---|---|
| Installed-browser page only (PWA) | A browser will not let a page accept a self-made certificate by fingerprint; with a certificate warning clicked through, a secure context for the camera and an installable app are not dependable; there is no way to hold a VPN. It stays the route for an instance behind a public certificate (cloud), and the app's page is written so it runs in a plain browser too (it falls back to the browser's clipboard and storage). |
| Fully native UI (Kotlin, Swift) | Two more UIs to write and keep equal to the SDK apps; against "small app plus installed browser". |
| Rust core through the NDK with a native UI | Needs the NDK and per-architecture builds for no gain today: the web view runs the same Rust as WebAssembly on every architecture, and the APK stays 111 KB. Revisit for the in-app WireGuard tunnel, which cannot live in a web view. |
| A cross-platform toolkit (Flutter, React Native, Tauri, Capacitor) | Third-party runtime shipped inside our app; against build in-house. |

**Android route (D-MOBILE-02): no Gradle, no AndroidX, no Google Play services.** The package is built by the platform's own tools (`aapt2`, `javac`, `d8`, `zipalign`, `apksigner`) from one Java file, three resources and the page. Those tools and a JDK are build-time tools installed by the person from the vendor (the Android SDK has its own licence terms, which the person accepts when installing it); none of it is in any IYAKKI image or in the APK. The APK contains only our code.

**iPhone:** not built. The same page and module run in a WKWebView shell; what differs is the shell (Swift), the certificate check (`URLAuthenticationChallenge`), and that installing on a phone needs an Apple developer account and signing (owner). An iPhone can already use an instance behind a public certificate through its browser.

## 3. Architecture

```
phone                                                       instance (IYAKKI computer)
+------------------------------------------------------+    +----------------------------------------+
| shell (Android: one Java file)                       |    | core                                   |
|  APP view: dist/mobile/app + core.wasm               |    |  client endpoint  /connect, /client/ws |
|   no network; may call the shell                     |    |   (iyakki-remote, F-CLIENT-01..09)     |
|  COMPUTER view: the instance's own /connect page  ---+--->|  client link + devices (clientlink.rs) |
|   no shell functions; only the instance's address;   |TLS |  broker, approvals, audit              |
|   only the pinned certificate                        |pin |  NOT YET: offer, clipboard sync, radio |
+------------------------------------------------------+    +----------------------------------------+
```

* **Two web views, kept apart.** The app's own page is served from the package under a made-up address (`https://app.iyakki.invalid/`, never resolved: the shell answers those requests from its files and refuses every other request), with a strict content policy. Only this view gets the shell's functions: the phone's clipboard, the saved list of computers, a look at an address's certificate, opening a computer. The instance's page runs in a second view that gets none of them, may load nothing from anywhere but the instance, and may not navigate away.
* **Everything through the core** still holds: the phone is one more client of the core's client endpoint. It never reaches Linux or a device of the instance; the instance decides what the signed-in person's role allows, asks for approvals on its own screen, and logs. Everything new on the instance side is an additive core API (new capabilities and messages on the client session, a new facet for mobile pairing); nothing existing changes.
* **The shared core is pure.** No socket, file, clock or random number inside `iyakki-mobile-proto` and `iyakki-mobile-pair`: bytes and the time are handed in. That is why all of it runs in unit tests, in node, and in a web view.

### 3.1 The AI IDE on the phone (scope 1)

Today: the phone shows the instance's client page, which is the same picture a desktop browser gets. Whether the AI IDE is usable at phone size is unknown until it runs on a phone (owner test, step C of the install note). The background workspaces (F-IDE-92, 93) and the fleet Board are apps of that same instance, so they come with it; reaching **another** instance's IDE is "connect to that instance" (section 6).

Planned (F-MOB-13): the client session tells the instance its size class (the SDK already draws at three size classes), so the shell opens the IDE in the compact class, with chat first and the Board and workspace list one tap away. No new UI code on the phone: the SDK apps are the UI. A status digest for the phone's home screen (what waits for a person, what is blocked) comes from the existing `work_digest` (F-IDE-93) over the client session (F-MOB-14).

## 4. Pairing by QR code

Two codes are understood by the phone; one is made by an instance today.

**Today's client link** (works now with an instance that has Connect a client turned on): `https://HOST:PORT/connect?pin=SHA256#TOKEN`, as `clientlink::link_url_pinned` writes it and Settings shows it as a QR code. The phone reads it (`iyakki-mobile-pair::link`), asks "Connect to this computer?" with the address and the start of the fingerprint, and opens the link in the computer view. The instance's page then enrols the device key as it does in a browser tab. The link is not signed: the trust is that the person scanned it from the instance's own screen, and from then on the fingerprint.

**The signed offer** (the phone reads it; the instance does not make it yet, F-MOB-07): what a phone needs beyond the link is more than one address (at home, and inside the home network for the VPN), a name, and the instance's public key so a later offer or a list of "my computers" can be checked. Format (`iyakki-mobile-pair::offer`): `IYMP`, version, issued, lifetime (at most 900 s, the client link's own limit), the one-time token, the certificate fingerprint, the name, up to 4 addresses each marked direct or VPN, the instance's Ed25519 public key, and a signature over all of it with a fixed prefix. A usual offer is 219 bytes and fits the in-house reader (version 10, 271 bytes); the same bytes also have a link form (`https://HOST/connect/m#BASE64URL`) for a phone's own camera app, where the offer sits in the fragment (never in a server log) and the host in front is not believed.

* **Signed:** any changed bit is refused (tested for every byte). The first time, the phone has nothing to check the key against; what it trusts is the camera pointed at the instance's screen. After that the key is remembered: an offer "from" a known instance with another key is refused with "paired before with a different key", and nothing is changed.
* **Short-lived:** refused after its lifetime, and when dated more than two minutes in the future (a wrong clock is named as such).
* **One use:** the token is the client link's one-time token; the instance keeps only its SHA-256 (`iyakki-mobile-pair::book`, and on a device `clientlink::redeem_token`). A photo of the code is worth nothing after the first phone used it.
* **Revocable, twice:** an open offer can be taken back before it is used (`OfferBook::cancel`, `cancel_all` when the switch goes off), and a paired phone is cut off by revoking its device (`clientlink::revoke_device`, which exists: its key stops working at once and its session closes).

What the person sees on the phone: name, the first digits of key and fingerprint (the instance shows the same digits beside the code), the addresses, the seconds left, and one button. What the instance asks: making an offer or a link is an approval on the instance's screen (a hard ask: every time); the chat tools are in section 10.

## 5. Security

**Who may connect.** Only a device that was enrolled with a one-time token made by a signed-in person on the instance, and only while that device is not revoked. The device proves which phone it is (an Ed25519 key, signed challenge per connection, CLIENT-SPLIT-DESIGN.md section 5); **the person still signs in with their password**, so the vault unlocks and roles apply. A device key alone opens nothing. The client endpoint is off unless Connect a client is on.

**What the shell enforces on the phone (built, checked on the emulator):**
* The instance is reached only at an address whose certificate has the pinned fingerprint. The shell looks at the certificate first (a connection that sends nothing), and the web view's own check runs again on the real connection; a certificate that changes between the two is stopped. A wrong certificate opens nothing and the screen says so.
* The instance's page gets no shell function, loads nothing from another host, and cannot leave the instance's address. The app's own page has no network at all.
* Phone camera and microphone are refused to the instance's page in this build (the plan needs the approval on both ends first, CLIENT-SPLIT-DESIGN.md 7b). The camera is given to the app's own page only, for scanning.
* Permissions: network, "is a VPN on", camera. No storage, location, contacts or microphone. No backup of app data. No cleartext traffic.
* The token and clipboard contents are never printed (`Debug` of the Rust types hides them; tested).

**Approvals on the instance (existing rules, CLIENT-SPLIT-DESIGN.md section 7; the mobile parts follow them):** clipboard, file exchange, camera and microphone each need an approval on first use, per device, listed in Settings, Devices; hard asks ask every time; every call is audited with device and person.

**Revocation.** One click in Settings, Remote access, Devices (or the chat tool): the device's key stops working, open sessions close, a running radio stream gets `Stop(Revoked)`. Forgetting a computer on the phone removes it from the phone only, and the screen says to revoke on the computer as well.

**Known limits, stated plainly.**
* The device key lives in the web view's storage (as in a browser tab), not in the Android key store yet (F-MOB-17). Anyone who can unlock the phone and open the app reaches the instance's sign-in page, where the password is still asked.
* A link without a fingerprint (an instance behind a public certificate) relies on the phone's certificate store; the screen says so.
* For a certificate the phone trusts by itself, the web view reports the certificate only after the page loaded, so the pin comparison comes after the first request; the shell's own look before opening covers the usual case, and the gap needs an attacker with a publicly trusted certificate for the instance's address.
* The debug key of the APK is not a release key. The first install is trust in the file the owner copied.
* The first pairing trusts what the camera saw. That is the design, not an oversight: there is no earlier secret to check against.

## 6. Two ways to an instance

The choice is a pure function (`iyakki-mobile-proto::route::choose`), given the person's mode, the instance's addresses and what answered where:

| Mode | Behaviour |
|---|---|
| Automatic | direct addresses first (the short way at home), then through the VPN when a tunnel is up |
| Only through the VPN | never touches a direct address, not even to look; with the tunnel down nothing is tried (fail closed) |
| Only directly | never uses the tunnel |

Rules: an address is used only when it answers with the pinned certificate; one that answers with another certificate is never used and is reported, and it does not stop the search on the other addresses (on a foreign network a stranger's device may sit at the home address). Every failure is a sentence: the VPN is off, no VPN is set up, something answered but it is not this computer, nothing answered.

**(b) Directly to one instance:** built. Phone and instance on the same network (or the instance on a public address).

**(a) Through the VPN to home, then to any instance:** the shape is decided, the parts are not all built.
* *Today:* the shell sees whether any VPN is on on the phone and the chooser uses the "through the VPN" addresses then. The tunnel itself is the phone's own VPN (for example the person's WireGuard app to a home router). The app has no tunnel of its own.
* *Home side (F-MOB-18):* IYAKKI's VPN code is a client connector today (F-VPN-01 to 17). Reaching home needs a WireGuard **listener** on one instance ("home gate") with a peer per phone: the same in-house generic-netlink code, `listen-port` and peers instead of an endpoint. The home gate shows the phone's WireGuard configuration as a QR code (the in-house encoder holds it), so the person's own WireGuard app, or later ours, takes it by camera. Opening a port at home is a network decision: owner.
* *Phone side (F-MOB-19, unparked 2026-12-07, D-MOB-19, EXPERIMENTAL):* the app runs its own WireGuard tunnel (Android `VpnService`) from the profile kept on the phone (F-MOB-26): a list of profiles with one VPN switch, a state line, last handshake and bytes on the VPN screen, a notice with Stop, and Android's own one-time question that only the person answers. Only this app's traffic goes through it (`addAllowedApplication`); the kill switch holds this app's traffic back while the tunnel is down. It needs no home gate: it goes to the server the profile names. Per computer, `Connection: Direct (no VPN) / <a profile>` with `When connecting / Always on` (press and hold a computer; F-MOB-126; before 2026-12-07 evening: `VPN for this computer: Off / When connecting / Always on`): the first connection that needs the tunnel starts it, the last one to close stops it, two computers share one (`iyakki-mobile-proto::vpnuse`); the route choice (section 6, F-MOB-03) reads that setting and the tunnel's state, and a computer that uses the VPN is not reached directly under "Only directly". The engine is `crates/iyakki-wg-engine` (Rust, tested) and its twin `WgEngine.java` in the app (no NDK on the build machine; the NDK build is parked, F-MOB-54). Still parked: the home gate (F-MOB-18), split tunnelling beyond this app's own allow-list, an OpenVPN-protocol tunnel in the app. To try it: install the APK, keep a WireGuard profile on the VPN profile screen, press Start VPN, accept Android's question. Tested on an Android 14 emulator against the Rust engine (`dist/mobile/emutest-vpn.mjs`); the real phone run is the owner's (Manual needed).
* *Any of my instances (F-MOB-20):* once at home, the home gate hands the phone a signed list of the person's instances (name, id, fingerprint, home address), signed with the key the phone learnt at pairing; the phone shows them all (`route::survey` already answers per instance) and each one still needs its own enrolment and the person's sign-in. The list comes from the fleet record (FLEET-AND-MODEL-ROUTER-PLAN.md); an instance that is not in the person's fleet is not listed.
* *OpenVPN hand-off (F-MOB-51, D-MOBILE-42):* the VPN profile screen detects OpenVPN Connect and OpenVPN for Android and opens the installed one at its import screen with the kept `.ovpn` (a VIEW intent for that one app with a read grant, through the app's own read-only content provider; the file is removed when the profile is removed and at every start). The app never starts the tunnel (those apps have no API for it); when the person comes back the page says whether a VPN is on.
* *Find computers (F-MOB-60, F-MOB-61, D-MOBILE-43):* with a VPN to home on, the phone can look for IYAKKI computers on the networks it is on (from the tunnel's addresses and routes) or on a range the person types, only on a tap and only at private addresses (at most 1022, 32 at once, 600 ms each, a Stop button). A computer answers `GET /.well-known/iyakki` with its name, version, certificate fingerprint and whether client connections are on, nothing else; the phone reads that with a look-only certificate check and drops an answer that does not name the certificate shown. Tapping a result goes through the same fingerprint check as an address typed by hand. `iyakki dev discover` (and `iyakki discover`) does the same from a PC and the chat tool `find_computers` asks before it probes.

* *Automatic VPN and Connect and find computers (F-MOB-152, F-MOB-153, D-MOB-AUTOVPN-1, EXPERIMENTAL, 2026-12-07):* with a WireGuard profile picked, a computer that does not answer directly starts the app's own tunnel by itself (direct first; "Starting VPN NAME..."), Only directly never starts it, Only through the VPN always does, a computer's own Connection wins; Android's one-time VPN question is asked right after a profile is created or picked and again at the connect step; the tunnel an auto start made stops with the session unless Always on or the manual switch needs it. Each computer row says how it connects (Direct, the profile, Automatic). The VPN screen has one action, Connect and find computers: it starts the profile and looks through the tunnel at the saved VPN addresses of computers paired before (saved fingerprint required), listing Reachable (with Open) and Not answering; only paired or added computers can be found this way, there is no scan of the VPN. Add by VPN address reuses the address form. Tested on an emulator (`dist/mobile/emutest-autovpn.mjs`, Rust peer plus a host TLS server); the real phone run is the owner's. The Home tile is still called VPN profile (Rust text).

* *Settings page and gear gone; the computer's menu (F-MOB-154, D-MOB-MENU-1, EXPERIMENTAL, 2026-12-07):* the first screen's top bar has the clock, the speaker and Home, no gear. Per computer: a compact face (name, one line `Connects: Direct`, Connect, a ⋮ button) and a menu (⋮, or the long-press sheet's More options) with Details (every address, fingerprint, how it was reached), Open as (radio), Connection (Direct or each WireGuard profile, radio, then When connecting / Always on), Watching (Off or Tell me when an agent needs me), Forget (asks first). Global: Scan, By address, Find computers, VPN, Paste a link, QR, Clipboard, Files, Radio are tiles; the Connect choice (Automatic, VPN only, Direct only) is a radio list on the VPN screen; Paste a link opens the scan screen at its paste box. Nothing was dropped, only moved. The failure banner keeps its words and adds `Try Find computers.` on Wi-Fi. Find computers now waits 1500 ms for each address (was 600): a slower computer answered too late on Wi-Fi. Code: `dist/mobile/app/computermenu.js`, tests `dist/mobile/test/computermenu.test.mjs`, `dist/mobile/emutest-menu.mjs`.

### 6.1 Try the app's own VPN on a phone (what needs the owner's hand, 2026-12-07, screen redone 2026-12-07 as F-MOB-126)

The VPN screen is a list like Radio's (lane mobvpn2): None, then one row per profile with a radio dot for the active one, its name, its type and a state line; **+** in the title bar adds a profile; the three-dot menu of a row has Rename, Edit, Save as a file, Delete (with a confirm; OpenVPN rows also have Open the OpenVPN app). One switch starts and stops the tunnel of the active profile; the kill switch is a plain option under it.

1. Install the package: `adb install -r iyakki-mobile-0.1.0-alpha.14-experimental-debug.apk` (the same debug key as before, so it updates in place; the profile you kept before is already in the list as **WireGuard**, picked).
2. Tap **+**. Type: WireGuard (.conf) or OpenVPN (opens the OpenVPN app). Name: any, must be new. Paste the profile or tap **Upload file** (Android's own file picker). **Create** turns on only when the profile reads; if not, a plain sentence says what is missing (no PrivateKey, a bad Endpoint, no AllowedIPs); lines that run commands are counted and never run; unknown lines are counted and ignored. A key is never shown: Edit says "PrivateKey: stored, hidden" with Replace.
3. Tap a row to pick it. Turn the **VPN** switch on. Android shows its own question "allow IYAKKI to set up a VPN connection": **that tap is yours** (OK). The row then says "Connected 2 min, 1.2 MB". Turn the switch off to stop (or Stop in the notice).
4. Per computer: press and hold a computer, **Connection**: Direct (no VPN) or one of the WireGuard profiles; a profile adds **Use it: When connecting / Always on**. One tunnel is shared: a computer that wants another profile while one runs is told to stop the first.
5. Delete a profile that a computer uses: it asks first, and those computers then connect directly (a notice names them).
6. What to look for and tell us: a phone older than Android 13 says in words that X25519 is missing; a server that does not answer shows "waiting" and, with the kill switch on, this app's traffic is held back; the radio goes through the tunnel too while it is on (pick Direct for the computer, or stop the tunnel, to listen directly). Also try Upload file with a real `.conf` from the phone's storage (the emulator run used a fake file).

Storage: the list is one private entry of the app (SharedPreferences, `allowBackup` false, no cloud backup) plus the run copy of the active WireGuard profile that the tunnel service reads (it is cleared when no WireGuard profile is active); no key goes to a log or a message (the emulator run greps the log for it).

## 7. Clipboard, two way

**Today, with no network at all:** QR codes. Phone to instance: Make a QR code (typed, or the phone's clipboard), shown to the instance's camera (the Scan app; the shell's clipboard scan is F-SHELL-49). Text over 271 bytes is cut into parts shown in turn (`qrparts`, at most 32,000 bytes); the receiver takes them in any order. Instance to phone: scan any QR code the instance shows; its text can be copied to the phone's clipboard. Reading several parts on the instance side is not wired (F-MOB-09).

**Over the session (EXPERIMENTAL, built 2026-12-06 as F-MOB-10 and F-MOB-50, D-MOBILE-40 and 41; not yet run between a real phone and a real computer, KI-4961):** the computer keeps its five most recent text copies; the computer's own client page lists them next to the phone's clipboard, sends a text either way and can make a listed item the computer's clipboard (messages `clip_list`, `clip_offer`, `clip_get`, `clip_set`, capability `clipboard.sync`, the per-device switch off by default, a card on the computer at the first use, the chat tools `mobile_clipboard`, `mobile_clipboard_send`, `mobile_clipboard_set`). The app's Clipboard screen opens that page at the list. "Keep in sync" is a switch on that page, off by default, with its consent text. What follows is the design the rules were written for: one `ClipSync` on each end (`iyakki-mobile-proto::clip`).
* Kinds and limits: text (256 KiB, UTF-8, no NUL), address (2,048 bytes, `http` or `https` only), PNG picture (2 MiB, its own switch). Anything else is refused before it is sent or applied; a head that claims more than the limit is refused on the claim.
* Both directions are off until the person turns them on, per device, with the instance's approval on first use (the existing `clipboard.client` hard ask of F-CLIENT-04 stays for the button; automatic sync is a new, separate switch).
* Loop prevention: applying a received item makes the platform report a change; that report is recognised and not sent back. Also dropped: an item carrying this end's own id, an item whose number is not newer than the last from its sender, and automatic sends less than 300 ms apart.
* A sensitive item (a password manager's copy) is never sent by itself, only on the person's button, and the mark travels so the other end does not pass it on either.
* Transport: a binary message on the client session (`clipboard.sync`, additive beside today's `clipboard_put` and `clipboard_text`), so it rides the pinned TLS connection and the instance's audit. On Android an app reads the clipboard only while it is in front, so "automatic" on the phone means "when the app is opened", and the screen says so.

## 8. Radio on the phone

**Today:** unknown, to be tried by the owner (step D of the install note): the instance's client page already carries the session's sound to the page (F-CLIENT-03, plain samples, about 190 KB/s), and the shell lets the page start sound without a tap. If that works, RADIO is heard on the phone with no new code, at a high data cost.

**Planned (F-MOB-11, F-MOB-12), frames written and tested (`iyakki-mobile-proto::radio`):**
* The instance's RADIO app streams to the phone as four messages: `Start` (coding, rate, channels, station), `Audio` (number, time, up to 16 KiB), `Meta` (title), `Stop` (ended, stopped, revoked, replaced, error).
* Two codings: the station's own compressed stream passed on unchanged (MP3, AAC in ADTS, Ogg; the phone's own decoder plays it; about 16 KB/s for a usual station; nothing is converted) and plain samples for sound the instance had to decode anyway. No encoder is written and none is planned (an in-house Opus encoder stays unwritten, CLIENT-SPLIT-DESIGN.md 7e).
* The receiver's reorder buffer takes frames in any order, drops doubles and late ones, names a hole as a hole, and holds at most 64 frames.
* Rules from CLIENT-SPLIT-DESIGN.md 7b hold: sound has one side per session (the phone plays, the instance's speakers stay quiet unless the person chooses both), the station is chosen on the phone through the same RADIO app, and the instance fetches the station, so the phone talks to nobody but the instance.
* Transport: binary messages on the client session first (one connection, in order, already pinned and audited). A datagram transport is not planned: at radio bit rates over TCP the reorder buffer is mostly idle, and it is there for the day the stream moves.
* Background play on Android (screen off) needs a foreground service with a notification in the shell: planned with F-MOB-12, and it is the first thing that needs one more permission.

## 9. Test plan

| Level | What | State |
|---|---|---|
| Unit, build host | 63 tests of the rules in `iyakki-mobile-proto` (37), `iyakki-mobile-pair` (20) and `iyakki-mobile-wasm` (6): byte layouts, every refusal, every single-byte change, limits, replays, loops, the chooser on a fake network, the offer through real QR symbols made and read by `iyakki-qr` | run 2026-12-06, pass (red first: see the lane report) |
| Module | `dist/mobile/check-core.mjs`: the built module has no imports, the 13 exports, and a symbol made in the module reads back in the module (so the reader runs without a clock) | run in node 22, pass |
| Emulator | `dist/mobile/emutest.mjs` on an Android 14 x86_64 emulator with the system web view, against a pretend instance with a certificate made for the run: 21 checks (start, secure context, QR make and read back from drawn pixels, several codes, clipboard and storage through the shell, no network for the app's page, the camera opens and the scan loop runs, connect at the pinned certificate with the token, no shell in the instance's page, Back closes, wrong fingerprint, wrong certificate asked directly, another address refused, a certificate that changes after the look, a computer that does not answer) | run 2026-12-06 on the delivered APK, pass |
| Real phone, real instance (owner) | the install note's steps A to H: scan the instance's code with a real camera, the client page and the AI IDE at phone size, RADIO sound, reconnect without a code, QR to the instance's camera, another network with a VPN | **not run**; Test stays at 50 or below until it is |
| Later | a real instance in QEMU serving `/connect` to the emulator (no phone needed, proves the real page in the shell); a second phone with a photo of a used code; revoke while connected; airplane mode during a stream | planned with the instance wiring |

How to run: `rcargo WORKTREE test -p iyakki-mobile-proto -p iyakki-mobile-pair -p iyakki-mobile-wasm -p iyakki-qr`; `sh dist/mobile/build-core.sh OUT.wasm`; `ANDROID_HOME=SDK sh dist/mobile/build-apk.sh --core OUT.wasm --out DIR`; start an emulator, then `node dist/mobile/emutest.mjs --apk FILE --adb PATH --serial NAME`. The emulator test drives the page through the web view's debugging socket, which is open on an emulator image; on a phone it needs a debuggable build (not what is delivered).

## 10. Rows and chat tools

Rows `F-MOB-01` to `F-MOB-81` in `FEATURES.md` (22 onward: sections 13 and 14; 40 to 53: section 16; 80, 81: section 15). Built parts are `partial` with Test 30 or 50 (fakes, an emulator); the instance side and the real-phone proof are honest `planned` rows or Manual `needed`.

Chat tools (none exists yet; each is part of the row that wires its feature, with the approval named): `mobile_offer` (make a pairing offer; hard ask, every time), `mobile_offers` (list open offers; free), `mobile_offer_cancel` (asks), `mobile_devices` (free; the existing device list), `mobile_revoke` (asks; the existing revoke), `mobile_clipboard` (per device: off, send, receive, both, pictures; asks), `mobile_radio` (stream to this phone on or off; asks), `mobile_gate` (home gate on or off, the phone's VPN peer; hard ask). Each needs its row in `CHAT-REACHABILITY.md` when it is written.

## 11. What needs the owner

1. **A real phone run** of the APK (install note beside it): steps A to H, with what happened at each. Every Test above 50 waits for this.
2. **Home gate:** may an instance listen for WireGuard from outside (a port forwarded on the home router)? Which instance is the gate?
3. **Release signing and stores:** a release key kept like the Secure Boot key (outside the repository, two copies); whether the app goes to a store at all (a Play account, an Apple developer account) or stays a file on the release page.
4. **iPhone:** an Apple developer account and a Mac with Xcode are needed before a shell can be installed on a phone.
5. **Approval wording** for the new cards (pair a phone, clipboard sync, radio to a phone, home gate) and whether clipboard sync may ever be automatic on the instance side.

## 13. Round 2: the owner's first run on a real phone, and Home (2026-12-06)

The first APK ran on the owner's phone the same day. What came back, and what was done about it. Decisions D-MOBILE-07 to D-MOBILE-11; rows F-MOB-22 to F-MOB-30.

### 13.1 "QR scan works, but no connect options"

* **Add by address (F-MOB-25, built).** Home, Add by address: an IP address or a name, a port (8443 when empty), a name, and optionally the certificate fingerprint and a one-time code as the computer's Settings show them. A pasted `https://host:port/...` works too. **Without a fingerprint nothing is saved yet:** the shell looks at the certificate the address shows, the screen shows its fingerprint as the computer writes it (`AB:CD:..`) and says to compare it with Settings, Remote access; only the person's "It is the same" pins it and saves the computer. No answer at the address: not added, and said why. This is trust on first use, said as such; it is the same trust as the QR code, with the person's eyes instead of the camera.
* **VPN profile (F-MOB-26, built as far as Android allows without third-party code).** Home, VPN profile: pick a WireGuard `.conf` or OpenVPN `.ovpn` with the phone's own file picker, or paste it. The app keeps it in its private storage (no backup, never logged) and shows only a summary that has no field for a secret (`iyakki-mobile-proto::vpnconf`: the kind, where it connects, what goes through it, whether it holds a key, whether it asks to run commands; the lines of an OpenVPN inline block are never read). **The exact limit:** Android lets only the app that owns a tunnel run it (`VpnService`), and there is no way to hand a profile to another app's tunnel. So the app does not run the tunnel. "Save as a file for my VPN app" writes the profile where the person chooses (the phone's own save dialog, no storage permission); they import that file in WireGuard (plus, Import from file or archive) or OpenVPN, connect there, and the app sees that a VPN is on and uses the "through the VPN" addresses. Running the tunnel inside the app is F-MOB-19 (an in-house WireGuard through the NDK), still parked; uploading a profile **to the IYAKKI computer** is the computer's own VPN page (Settings, Network, VPN), not the phone app.

### 13.2 "Can IYAKKI show a QR code that connects the mobile, including a one-time cert download?"

Yes, and the one it shows already does most of it. What the code holds and why no separate download is needed:

* The code from Settings, Remote access, Connect a client holds the address, **the SHA-256 fingerprint of the computer's certificate**, and a **one-time token** (used once, runs out in ten minutes, only its hash is kept, never in the audit log). The token enrols the phone; it can be taken back by switching client connections off, and the phone is cut off afterwards by revoking its device.
* The certificate itself does not need a download route: **every TLS connection begins with the server handing over its certificate.** The phone takes it from there, computes its SHA-256 and uses the connection only if it equals the fingerprint from the code. A separate "download the certificate" address would add an endpoint to protect and prove nothing more, so none was added (the stricter choice). After pairing the phone trusts that one certificate for that computer and nothing else: not the phone's certificate store, not another IYAKKI computer.
* **New (F-MOB-22, built on both sides):** the code now also carries the computer's other addresses after the fingerprint (`&alt=192.168.1.20:8443,...`, at most three; `clientlink::link_url_all`, used by both Settings pages). Before, the code held only the `.local` name, which a phone often cannot look up; that is the likeliest reason a scanned code would not connect. The phone tries every address and uses the first that shows the pinned certificate. The other addresses are only carried and only believed beside a fingerprint, since the fingerprint is what tells the computer from a stranger at the same address. A browser and the window program ignore the extra field. The longest such link is 240 bytes: one QR code the phone app reads.
* **Not built:** the signed offer on the computer (F-MOB-07: it adds the computer's own signing key and the "through the VPN" addresses), a chat tool that puts the code on the screen, and a WireGuard profile for home inside the code (that needs the home gate, F-MOB-18: until an IYAKKI computer listens for WireGuard there is no profile to hand out).

### 13.3 "The radio app can be local to mobile"

**Built (F-MOB-27).** Home, Radio: the phone plays the station itself. The list is the computer's own list of stations to start from (`iyakki-tile-api::radio_languages`, 81 languages, 368 stations with an https address; made into the package when it is built, so there is one list), plus stations the person adds. Android's own `MediaPlayer` fetches the stream straight from the station; a foreground service with a notification keeps it playing with the screen off; a media session gives Stop on the notification and the lock screen. Only `https://` stations (the app sends nothing unprotected; the screen says a plain-http station can still be played on the computer). The phone then talks to the station's server directly, which is what "local" means; it says so on the screen. Sending the computer's sound to the phone (F-MOB-11, 12) stays as an option, not built.

**The Radio page's look (F-MOB-150, 2026-12-07).** The screen follows the OS Radio: the OS dark colours, a now-playing card (station, language, place in the list, Previous, Play or Stop, Next, volume) and a level display of 28 bars in the cyan-to-magenta pair. A burger button in the header opens a side drawer from the left with All languages, My stations and every language with its station count and a find box; one choice is kept, and when the kept language is gone the first language is used. Back (the phone's key) closes the drawer first. The wave is real only where the page can hear the sound: in the Android app the phone's own player is native, so the page shows an animated level and SAYS so under the wave ('not the sound itself'); a live wave of the native player is F-MOB-151. In a plain browser a Web Audio analyser is tried on streams that allow it and the same labelled level is used when they do not. Frames: 30 a second, none when the page is hidden or nothing plays, 2 a second with reduced motion. Rules: `dist/mobile/app/radio-logic.js` (node tests `dist/mobile/test/radio.test.mjs`); screen: `radio.js`, `radio.css`; emulator test `dist/mobile/emutest-radio.mjs`.

### 13.4 The IYAKKI emblem

The launcher icon (adaptive: the emblem on the dark background, plus square and round icons at five densities) and the page header are drawn at build time from the emblem the OS shows (`crates/iyakki-shell/assets/logo.png`) by `dist/mobile/make-icons.py` (Pillow, like `dist/brand`). No picture is committed twice.

### 13.5 Home: "the mobile should have tiles/apps same as IYAKKI OS"

**Decided (D-MOBILE-10): the phone's Home is the computer's own Home, served by the computer, drawn by the UI SDK. There is no second list of apps anywhere.**

```
phone shell > COMPUTER view > the computer's client page (/connect)
                                 phone-shaped page: opens the app "home" in display-list mode
computer:  Shell::list_app_open("home")  ->  HomeData from the person's own Home
             (groups(), tile_gid(), the saved order, app_state(): the functions the computer's Home draws from)
           iyakki-app-launcher (SDK app) draws it: a group is a page, sweep or arrows, dots, a badge per tile, "N waiting for you"
           a tap -> the tile's key -> Shell::client_home_open(key): role, hidden apps, audit, then
               an app written on the UI SDK  -> its own tile for this client, shown in the same pane (display list, at phone size)
               any other app                 -> opened on the person's session screen; the page shows that picture
           leaving the app -> back on Home, with the list read again
```

* **Same names, icons, groups and order:** the data is made from `groups()`, `tile_gid()`, `app_gid()`, the person's saved order and `visible_tiles()`; the shell test checks tile by tile that a tile is on the client's Home exactly when it is on the computer's. The icon is the same drawing (the SDK's icon set has the shell's icons under the same names; one it lacks is drawn as the label's first letter). SETTINGS, which the computer keeps on its top bar, closes the Devices & System group, because a client has no top bar.
* **Pages:** a group is a page; a group with more tiles than fit goes on on the next page; a sweep left or right, the arrow keys or Previous and Next turn the page; dots show where you are. At 360 x 740 that is three columns of targets at least 88 units wide.
* **"Needs me":** each tile carries the count its app reports as waiting (`app_state`, the same source as the badge on the computer's Home). The AI IDE's inbox (lane ide-inbox, F-IDE-130 onward) puts its count there, so nothing is duplicated; the Home shows it on the tile and as one button, "N waiting for you", that goes to the next tile that waits.
* **No protocol change:** `home` rides the display-list messages that exist (`app_open`, `app_input`, `app_list`), so the client engine, the session and the core API are untouched. What a client may open directly stays the fixed list (SAMPLE, MARKDOWN) plus `home`; the other apps open only by a tap on the person's own Home, with every check of opening them on the computer.
* **The machine switcher** is the phone app's own first screen, My computers (direct, or through the VPN): Close in the bar over a computer goes back to it.

**What is true today, measured:** in the shell's test world 12 of the 43 tiles open as SDK apps inside the client (CHAT, VOICE, LEARN, RUNS, SAMPLE, MARKDOWN, FILES, RADIO, USAGE, FIREWALL, HOST FILES, SETTINGS); the other 31, **the AI IDE among them**, are not on a display list yet and open on the session screen, which at phone size is a picture of a desktop and hard to use. That number moves as apps move onto the SDK, with no change here. None of this has run in a browser or on a phone: the shell side is proven by unit tests, the page's part by node tests of its arithmetic.

**Not built (rows):** the count per computer on the phone's My computers list is built for computers the person watches (F-MOB-28; others show none), Store apps from the client's Home (F-MOB-29), a phone layout for the apps that are still pictures (F-MOB-13 stays), the chat tool for this (none needed: Home has no switch; the layout is changed by the existing `home_layout_group`).

## 14. Two faults found on the real phone (2026-12-06, night)

**The blank view (KI-4954, F-MOB-31).** On the owner's phone, reaching a Mac mini at home through an OpenVPN tunnel, the view of the computer stayed black. It was not the certificate (a pretend computer with a self-made certificate worked in the same view, WebSocket included; the "handshake failed -202" line in the log is the web engine's normal first attempt). Measured on the phone: the handshake completed, the request went out, no byte of the page came back; with small packets asked of the computer the page arrived. The app now carries the whole view through `PinnedRelay`:

```
COMPUTER view  --http, loopback only-->  PinnedRelay on the phone  --TLS, only the trusted certificate, small segments-->  the computer
  http://127.0.0.1:PORT/connect             one port per computer                                                          https://ADDR/connect
```

The relay rewrites what names the phone's loopback address (Host, Origin, Referer), so the computer sees its own page talking to it. Every byte of the view, the WebSocket of the session too, is under the one certificate check; a different certificate later is refused for all of it and offered for an explicit re-trust. What the person is told when it does not work: a refused port, no answer, no way to the address, a name that is not found, another certificate, each with a line of details and the VPN's state.

**The unread code (KI-4956, F-MOB-32).** The computer drew its code with light lines one pixel wide between the dark modules (separate squares at a display scale of 1.037); the reader never found such a code. The reader now tries a smoothed picture, and the page draws runs that overlap. The size of the code was not the fault: version 1 to 10 at every level reads from 2 to 16 pixels a module.

**Reading a photographed screen (KI-4957, F-MOB-34).** The reader was built on clean and lightly disturbed pictures and read none of eight real pictures of the Mac mini's code taken through the phone. Three things were wrong and are changed: finding the symbol through wide light lines (closing, smaller sizes), telling dark from light in modules the screen's light had eaten into (grey level against the neighbourhood), and sampling a large tilted symbol (a fit over every alignment pattern). Six of the eight are read now. The scan screen shows one small line of what the reader saw, for the next time it does not read. **The preview (KI-4958):** it starts by itself, with a tap button if it does not, and reading no longer waits for it.

**The computer's side (KI-4955, open).** Why full-size packets from the Mac mini do not reach a phone behind the tunnel is not found; the app's small segments are a workaround for the app only.

**OpenVPN (asked, not built).** The owner uses OpenVPN Connect (`net.openvpn.openvpn`, seen on the phone). The app sees the tunnel ("A VPN is on on this phone") and its connections go through it. Not built: a button that opens that app, and handing it the kept profile (an `ACTION_VIEW` of the `.ovpn` through a small content provider of our own, or its `openvpn://import-profile/` link); OpenVPN Connect has no interface for another app to start a tunnel, the separate "OpenVPN for Android" has one behind a consent (not installed here).

## 15. The VPN for the app only, and the radio (2026-12-06, late)

Owner: "can the mobile VPN be enabled just for the app, and local radio can still go via direct connection". What Android allows, and what the owner's phone answered:

* **A VPN for one app only is set in the VPN app**, never in ours: the app that owns the tunnel decides which apps use it (look for Per-app VPN, Allowed apps or Split tunnel there; the menu differs between VPN apps). The IYAKKI app shows what is the case: Home, VPN profile, "Which path will my traffic take?" says whether a VPN is on, whether this app goes through it, how a computer is reached and which network the radio uses (F-MOB-81).
* **Inside one app, traffic cannot be split unless the VPN allows it.** The radio is built to go out on a network that is not the VPN (F-MOB-80: a relay on the phone fetches the station over the network the rules pick). On the owner's phone, with OpenVPN Connect covering the app, the phone refused that connection ("not permitted"): OpenVPN Connect does not let an app go around it. With that VPN the radio follows the tunnel, and through the owner's home VPN the station did not play at all (KI-4971).
* **What does give "computer through the VPN, radio direct" today:** a VPN profile that routes only the home network through the tunnel (no redirect of all traffic). Then the phone's own routing sends the station outside and the computer inside, for every app, with no setting in ours. That is a change to the profile on the VPN's side.
* **Later:** a tunnel inside the app (F-MOB-19) could carry only the computer's traffic by construction.

**OpenVPN Connect from our app (asked: "the IYAKKI app interacts with the OpenVPN app and connects").** Read on the phone, read-only (`dumpsys package net.openvpn.openvpn`, version 3.7.3): it takes a profile by `VIEW` or `SEND` of a file or content address, has the address schemes `openvpn` and `openvpn-connect`, a quick-settings tile, and its VPN service; it shows no interface for another app to start or stop a tunnel. Not verified here: the vendor's start-with-a-profile-name extras for its main screen (not tried on the phone: it would have changed the owner's running tunnel). The hand-off of the kept profile and the button that opens the app are the other lane's rows (F-MOB-50, 51). Coming back to IYAKKI by itself when the tunnel comes up, and continuing the connection, is not built.
## 16. The SDK-drawn Home and the Mobile view (2026-12-06, D-MOBILE-12 and D-MOBILE-60)

### 16.1 The phone's own Home (built, F-MOB-40, 41, 42)

The app's first screen is drawn by the UI SDK, by the same app that draws a computer's Home for a client:

```
app page (WebView)                          core.wasm (iyakki-mobile-wasm, 519 KB, no imports)
  what the page knows, as lines   ------->    home::PhoneHome = Chrome (the OS top bar) over LauncherApp on the SDK's Host
  a finger, a key, a heartbeat    ------->    the SDK's input lines (ptr, key, tick, resize)
  display-list text              <-------    one frame of the whole pane
  engine.wasm + engine.js + uidisplay.js (the client engine's renderer, the files a computer serves) draw it with the page's fonts
  the tapped tile's key          <-------    local:scan, computer:ID, bar:settings, bar:sound, app:leave
```

* **Same look:** tiles, groups as pages, the page dots, Previous and Next, the sweep, the slide of the computer's own Home (250 ms, 0.12 of the width, ease-out), the bar with the title, the clock, the gear, the speaker and Home in the computer's order, Back at the left. 360 x 740 upright and 740 x 360 sideways; the launcher's tiles are at least two touch targets wide.
* **What is on it:** My computers (one tile each), Connect to a computer (scan a code, by address, VPN profile, paste a link), On this phone (QR, Clipboard, Radio). The list is in one place (`home::local_home`). The screens behind the tiles are the page's own (camera, forms, the radio): they are not SDK apps.
* **Bar:** the gear opens the list of computers (Forget, how each is opened, the way to connect); the speaker shows the phone's own volume panel; Home goes to the first page; Back goes one page back. The phone's Back key goes one screen up and, on the first screen, puts the app in the background.
* **When it cannot be loaded** (an old WebView without modules) the list of buttons is the first screen, as before.
* **Found on the way:** a finger's sweep never turned a page of a client's Home, because the page code sent only the press and the lift and the SDK makes a sweep only of a finger that moved. The page code now sends the moves (F-MOB-41); a computer serves it with its next image.

### 16.2 Two views of a computer (D-MOBILE-60)

| | Remote screen (exists) | Mobile view (new) |
|---|---|---|
| Who draws | the computer: its screen as a picture, or an SDK app as a display list | the phone: SDK apps as WebAssembly, the client engine's renderer |
| What crosses the network | pictures or display lists, every input | one small call and its answer per question |
| Which apps | every app | the ported ones; any other tile offers Open on the remote screen |
| Offline | nothing | the last answers stay on the screen, marked by the asking sentence; writes are refused until the computer answers again |

The person chooses per computer (default: Mobile view when the computer offers it), the phone keeps the choice, and the top bar of a connected computer switches at any time. The phone asks the computer's page for the view (`?view=mobile`); a computer that does not offer it, or on which the Mobile view is not switched on for this phone, shows its Remote screen and says why in one sentence (F-MOB-49; written, run in node with the real module, not yet in a web view against a real computer).

### 16.3 What crosses the wire

One call is one line, one answer is a few lines (`iyakki-mobile-apps::wire`; no JSON, bounded):

```
call 12 agents.talk<TAB>task-2                      ok 12 agents.talk
call 13 agents.tell<TAB>task-2<TAB>add one more test   agent<TAB>I wrote three tests.
                                                    no 14 agents.answer scope<TAB>This phone may not answer approval cards. ...
```

They ride the client session (pinned TLS through the relay on the phone, the device's key, the person's sign-in) as the additive message pair `port_call` and `port_answer` or `port_err`, under the capability word `port.calls` (F-MOB-48, built; D-MOBILE-61). `mobile.scopes` asks which scopes the computer holds for this device. The AI IDE's subtask level rides the same path: `agents.subtasks`, `search_talk`, `templates` (read), `tell_subtask` (answer); keeping or starting a saved start does not exist for a phone. The agent inbox's calls: `agents.agents`, `workspaces`, `talk`, `prefs` (read), `set_prefs`, `tell` (answer), `pause`, `resume`, `cancel` (control), `answer` (approve).

### 16.4 Scopes and the order of the checks

`work.read`, `work.answer`, `work.control`, `work.approve`, kept per device on the computer; the default is the first two. On the computer (`serve::serve_agents`): read the call; is it on the list of calls that exist for a phone; does THIS DEVICE hold the scope; only then the real port, which checks the person's role and asks its own approvals as for the computer's own screen. Audit: `mobile.call NAME RUN done|refused` for every write, `mobile.call.refused NAME RUN lacks SCOPE`; never a message, never a card's words; reads are not audited one by one (the inbox asks every few seconds). The phone checks its scopes first only to spare a round trip.

### 16.5 The phone's side of a port

An SDK port is asked while a frame is drawn and cannot wait for a network. `remote::RemoteAgents` therefore never waits: a read is put in the out queue once (while none of its kind is on its way) and answered from what the computer said last (`Asking the computer...` before the first answer); a write is queued and its outcome is the computer's own sentence when it arrives. The page takes the queued lines, carries them and hands the answers back.

### 16.6 Size and build

Budget: the apps' module under 1.5 MB before compression, first paint under 1 s on a mid-range phone, a round trip under 150 ms at home. Measured 2026-12-06: the apps' module `iyakki-mobile-apps.wasm` 535,056 bytes (523 KB; 205 KB with gzip -9), the client engine 533,621 bytes, the phone's own module with Home 535,287 bytes, the package 793 KB. First paint and round trips against the picture mode are NOT measured: no computer runs this build yet (KI-4992); the page module counts both (`mobileview.js` `stats()`: load, first frame, the median and the longest round trip) so the run only has to be made. Build: `sh dist/mobile/build-apps.sh` (a `cdylib` for `wasm32-unknown-unknown`, no imports, checked by `check-apps.mjs`), committed in `crates/iyakki-client-engine/assets` and served by the computer at `/connect/mobile-apps.wasm`.

### 16.7 What is built and what is not (2026-12-06, night)

Built: the computer's side (F-MOB-48: the message pair, the scopes per device in the approval book, the two screens, the shell, the chat tools `mobile_view_status`, `mobile_view`, `mobile_scopes`); the apps' module, the page module, the two served files, the Mobile view button and `?view=mobile`, Home on the bar to the Remote screen, a workspace opened on the Remote screen (F-MOB-49, in code and in node with the real module; never in a web view against a real computer). Built 2026-12-07: the switches per device on the Settings page (F-MOB-53, not yet seen on a screen). Not built: the computer's Home inside the Mobile view, the measured proof on a real computer (F-MOB-49), Features and the Board, Tasks, a run's plan steps drawn with a conversation per subtask (the calls exist), Chat, Files, Radio (F-MOB-52).

**On the real Mac mini (2026-12-06 16:55, build of head 1f76abe63, from the PC, no sign-in):** the two files are served (the apps' module 535,056 bytes with the committed SHA-256, not compressed on the wire, about 0.10 s over the home network after the first request), hello agrees on `port.calls` (72 ms from opening the socket), a call before the sign-in is refused `not_signed_in`. The phone's run was not made (the phone was locked, the Mac mini had just restarted): first paint and round trips are still to be measured.

### 16.8 To switch it on and try it (on a computer with this build)

1. Connect the phone once as before (Settings, Remote access, Connect a client; scan the code). 2. On the computer: Settings, Remote access, Connect a client, touch the phone's tile and switch Mobile view on (F-MOB-53); or ask the assistant: "switch the Mobile view on for <the phone's name>" (`mobile_view`; a card asks). 3. On the phone open the computer: its saved choice Open as: Mobile view is the default. The AI IDE's inbox comes up under the bar; Home on the bar is the computer's own screen. 4. To let the phone pause or stop work, or answer approval cards: "let <the phone> approve in the Mobile view" (`mobile_scopes`; asked every time).

## 12. To remove the mobile client

Delete `crates/iyakki-mobile-proto`, `-pair`, `-wasm`, `-apps` and `dist/mobile`, their four workspace lines and four lines in `dist/scripts/crate-layers.txt`, the test `the_mobile_client_crates_stay_small_leaves`, and park the F-MOB rows. The `iyakki-qr` change (no clock on wasm32) is harmless to keep.

## The phone's Files (F-MOB-70..73, D-MOBILE-50..53, built 2026-12-06, EXPERIMENTAL)

The owner's wish: when the SFTP file server of the connected computer is on, the phone can upload and download. It is built over the client session's own file door, not an SFTP client (D-MOBILE-50): the computer's page (opened by the Files tile at `?panel=files`) browses the person's own folders, downloads and uploads up to 8 MB a file, one transfer at a time with a queue for several uploads, percent and Cancel. The door is shut with words that say who must act while the file server is off; two per-device switches (browse and download, then save) are off by default; every file asks on the computer's screen; logs hold device ids and byte counts only (D-MOBILE-51). On the phone a download goes to the system save-as screen and an upload comes from the system picker; the page gets the one narrow interface `IyakkiSave` (D-MOBILE-52). Chat tools: `mobile_files`, `mobile_files_set`. Not built: resume and files over 8 MB (F-MOB-73). Not proven on a real phone and computer: KI-4980, KI-4981.

## Staying signed in on the phone (D-CONN-1, 2026-12-06)

The owner's report "Asks every time; reconnect automatic is not working": the old box kept the password in the page's tab memory and the app opens a new web view at each Connect. The answer is an opt-in box "Keep this device signed in" that keeps a device-bound resume ticket (never the password) beside the device key in the web view's app-private storage; the next Connect shows the ticket after the device key was proven, the computer rotates it, and the session it opens has no password so the vault stays locked (said in words). Removing the device, a sign-out, a password change, expiry (14 days sliding, 30 hard) or unticking ends it. Details, the threat model and what still needs the owner: ALPHA-8-DECISIONS.md D-CONN-1 and SECURITY-REVIEW-2026-12-04.md, Addendum. Rows F-CLIENT-11 to F-CLIENT-14. The app needs no change.


## 17. Watching agents from the phone: the feed, the notices and Ask the computer (2026-12-07, D-MOBILE-70..72, F-MOB-120..125, EXPERIMENTAL)

* **The feed.** `mobile.waiting` (work.read) gives the count and at most 20 titles of what waits for the person, plus a digest of the runs that moves only when an agent does. `mobile.watch` makes the session look every 2 s at most and push `port_event` (a third message of the `port_*` family, passed by the engine like the others) when the digest changes. No polling every 3 s any more when the computer knows the call. `mobile.watch on quiet` drops the picture stream.
* **The notices (Android, opt-in).** Default OFF. The consent text says the phone keeps one connection per computer open and that this costs some battery. A foreground service of type specialUse (dataSync is cut off after 6 h on Android 15), no Google services, no FCM. The service holds a hidden web view of the computer's own page in watch mode (`?watch=1`), which signs in with the kept resume ticket in the per-computer origin; Java only sees the narrow `IyakkiWatch` bridge. Channel Agents waiting; title `An agent needs you: workspace/title`; private with a public version for the lock screen; a tap opens the Mobile view; Reply (RemoteInput) only for questions, as one `agents.tell`, never an approval; Snooze 1 h through the inbox's own keeping. Reconnect backs off from 5 s to 5 min and on network change; a missing or refused ticket shows Sign in again (no password is ever asked); sign-out and Forget stop it. The watcher pauses while that computer is open in the app (one session per ticket).
* **The computer's veto.** Settings, Remote access, the device tile shows Watching: on/off; `mobile_notifications` (free) and `mobile_notifications_set` (asks every time, administrators) mute a device without touching its Mobile view scopes.
* **Ask the computer.** A phone without the Mobile view is told in words where to switch it on and may press Ask the computer: `mobile.ask` raises a hard card on the computer, `IYAKKI app on NAME asks to turn on Mobile view`. Only the person at the computer allows it, it is never auto-approved, and the phone switches by itself (read and answer only).
* **Proof and limits.** Rust fakes, a real-socket session harness, node tests, plain Java tests and an emulator run (18 checks); see KI-5520..5527. Not run on a real phone over hours.

* *QR page and QR wallet (F-MOB-156, D-MOB-QRWALLET-1, EXPERIMENTAL, 2026-12-08):* the QR page has only Scan a code and Make a QR code (no paragraph, no Back). A made code can be saved with a name; Wallet lists them after the phone's own lock (fingerprint, face, PIN, pattern or password); the file is AES-GCM under a Keystore key that needs that unlock (30 s); no screen lock means no save. Code: `dist/mobile/app/qrwallet.js`, `android/src/org/iyakki/mobile/QrWallet.java`; tests `dist/mobile/test/qrwallet.test.mjs`, `dist/mobile/emutest-qrwallet.mjs`.

## 18. The workspace browser and the feature browser on the phone (2026-12-18, F-MOB-176..189, EXPERIMENTAL)

Owner order 2026-12-18: two more tiles on the phone, a WORKSPACE BROWSER (the workspaces of a paired computer, their files and their runs) and a FEATURE BROWSER (the feature matrix: rows, status, Impl and Test, notes, and Run or Open from a row where the core offers a call). Both follow section 16: the phone draws, the computer answers small questions through the client session's `port_call`; the app layer never touches the computer's files or devices, the core's own call does, with the person's rights, approvals and audit.

### 18.1 Workspace browser (F-MOB-176..182)

* **Calls** (`iyakki-mobile-apps::browse`): `browse.dir SPACE PATH` (a folder: folders first, then names without case, at most 500 with the total and a cut flag), `browse.file SPACE PATH` (a text preview of at most 64 KB cut on a character edge, with the whole size), `browse.runs SPACE` (the runs of that workspace, the same lines as `agents.agents`). The list of workspaces is the existing `agents.workspaces`. All need `work.read`; no new scope (a separate files scope is a later choice if a person wants to give a phone the runs but not the files).
* **Order of the checks** on the computer: the call exists, the DEVICE holds the scope, the workspace name and the path are clean (relative, no `..`, no root, no backslash, no control character, 512 characters, 32 levels), and only then the port. A file with a secret-looking name (`.env`, keys, `id_*`, `*.pem`, `credentials.json`) is listed but never previewed; a binary is refused in words. Reads of folders are not audited one by one; each file opened is audited as `mobile.call.file WORKSPACE PATH`, never the content.
* **The phone's side** (F-MOB-180, `remote_browse::RemoteBrowse`, built on the same `Link` as `RemoteAgents`): a question is queued once, the screen is told `Asking the computer...` until the answer, the last answer is kept per folder, file, run list, page and row (32 of each), a refusal is kept as the computer's sentence, and a question is asked again only on a refresh or after the connection dropped. A missing scope is said at once. No screen draws these answers yet, so there is no wasm export or page code for them.
* **Screens** (F-MOB-181, built on fakes 2026-12-18): `PhoneShell` is the one SDK app of the Mobile view; `PhoneView::new` is unchanged (it opens on the AI IDE), `PhoneView::with_tiles` (and a fourth line `tiles` in `ma_open`) opens on a menu of AI IDE, Workspaces and Features. `BrowseApp` draws the workspace list with each workspace's counts, a folder page (folders first, title as a path, Up, Runs, Refresh), a text page, and the workspace's runs as a plain list. Esc or Back goes up one step, from the top of a tile to the menu, from the menu out of the view. The page asks for the tiles with `?tiles=1` (client page, `mobileTiles`), which the phone app adds only for a computer whose setting `Phone tiles (experimental)` is on (computer menu, default Off, shown only for the Mobile view; `computermenu.tilesParam`). `mobileview.js` `open({ tiles })` writes the fourth line of `ma_open`. The committed apps module was rebuilt on a Mac for this (610,221 bytes, no imports). Not run on an Android emulator: the Mac build hosts have no Android SDK and no node, and the emulator is not started on the AMD PC; KI-43602: that module came from a Mac build and must be rebuilt on the AMD PC (`sh dist/mobile/build-apps.sh`, path-remapped like the voice tile wasm, KI-37961) when this branch is merged; the node tests (`mobileview.test.mjs`, `computermenu.test.mjs`, `check-apps.mjs`) were run on the AMD PC because they are light and need no build.
* **The core's side** (F-MOB-182, `core_side`): `FilesBrowse` is a `BrowsePort` over the SDK's own `AgentsPort` (the person's workspace list gives the folder of a workspace name) and `FilesPort` (the core's files facet, named `mobile-view`, which keeps the person's rights, asks its own permission for a folder of the home in Settings, Apps access, and audits). `iyakki-apps` `mobile_view::port_call_with` routes by the call's name: `browse.*` and `features.*` to the two browsers, the rest to the agent inbox. No new scope, no new core call, `port.calls` unchanged. Limits: whole text files only (over 1 MB is refused in the core's words, ranges are F-MOB-174), no change times, a folder outside the home is refused, and the home prefix is not yet handed in by the real wiring (KI-43600).

### 18.2 Feature browser (F-MOB-183..189)

* **Calls** (`iyakki-mobile-apps::features`): `features.page STATUS AREA WORDS OFFSET` (50 rows a page with the total; STATUS is planned, partial, done, deprecated or `manual` for rows that need a person), `features.row ID` (status in plain words, Impl and Test, Manual, the tests named, notes cut at 2000 characters, and the label of a Run or Open button only when the core offers a call for that row), `features.act ID` (`work.control`: the core's own call, its own approval card on the computer, audited as `mobile.call features.act ID done|refused` by the row id only).
* The matrix text comes from the computer's port; the parser reads rows by finding the status word, so a bar in a title does not move the columns. Honest wording: a partial row says its numbers and that a person must try it when Manual is needed; a planned row says it is not built.
* **Feature source** (F-MOB-182, `core_side::FilesMatrix`): the FEATURES.md of the first workspace that holds a readable one, read through the same files port (up to 16 MB). The core offers no row-to-call map yet, so no row shows a Run button and `features.act` is refused in words; the day the core has a map, only `FeaturePort::action` and `act` change.
* **Screens** (F-MOB-188, built on fakes 2026-12-18, `FeaturesApp`): a Features tile with one Filter button that cycles All, Planned, Partial, Done and Needs a person (a row of chips would leave the pane at 3x text), a paged list, the row page, and Run or Open behind a second question (`Ask the computer to ...?`, Yes, do it, Cancel) before the call goes; the computer then asks its own approval.
* **Row-to-call map** (F-MOB-187, `actions`): a plain text map the computer keeps (`ROW-ID<TAB>label<TAB>call`, 200 lines, unsafe lines dropped, first line of a row wins) and a `Runner` trait for the core's own calls; `MapFeatures` offers a row only when the runner knows its call. Built and tested on fakes, additive, NOT wired: the core has no call by name for a chat tool or an app open, and which rows get a button is the owner's choice (KI-43601). No chat tool was added for the browsers: they read through calls the computer already offers to the assistant (files, work), and Run will go through the core's own approval. **Real run** (F-MOB-189): the owner's phone.

### 18.3 What ran

Red runs, said exactly: `mobile_features` and `mobile_remote_browse` and `mobile_browse_screens` and `mobile_actions` each have a captured red (the module or function missing, a compile error) before the code; `mobile_browse` and `mobile_core_side` and the `iyakki-apps` routing test were written together with their code and have NO separate red run (the first `mobile_core_side` run was green); the key change in `remote.rs` made the existing `mobile_view` test go red once and was fixed.

Rust tests first (red: the modules did not exist; green after), `cargo test -p iyakki-mobile-apps` on a Mac: `mobile_browse` 10, `mobile_features` 8, `mobile_core_side` 5, `mobile_remote_browse` 6, the earlier 17 unchanged (one of them, `mobile_view`, went red when the link's key changed for all calls and was fixed so only browser calls key by every argument). `mobile_browse_screens` 7, `mobile_actions` 3. In `iyakki-apps` (`--features testing`, Mac): the 5 `mobile_view` tests, including the new routing test over the real work facet and an in-memory files port. All over fakes, so Test stays 50 on the built rows; planned rows are 0/0. Nothing ran on a phone.

### 18.4 What the owner's phone run must check (F-MOB-189, when the screens and the core side exist)

Open a paired computer, the Workspaces tile: the list matches the computer; walk into a folder and back by Back and the breadcrumb; a `.env` is listed but its preview says no; a picture says it is not text; a long file says it is cut. Features tile: filter by partial and by Manual needed, page to the end, open a row and compare the numbers with the computer; Run appears only on a row with a call, asks on the computer, and a phone without the control scope is told so in words. Measure first paint (under 1 s) and a round trip (under 150 ms).

### 18.5 Triage of the parked F-MOB rows (2026-12-18)

Looked at every F-MOB row whose notes say PARKED, for what can be done honestly on a Mac over fakes or node and wasm checks. Two changed; the rest stay parked with their reason.

* **Changed.** F-MOB-92 (rename): the owner's wish is met by the menu sheet F-MOB-154 built after the park, so the row now points at it (partial 100/50, node tests, Manual needed). F-MOB-52 (more tiles): re-scoped, since Features (F-MOB-188) and the folder browser (F-MOB-181) exist; Board, Tasks, Chat and Radio stay parked.
* **Parked, needs a phone or the Android SDK:** F-MOB-13, 171 (compact AI IDE layout, judged by eye on a phone), F-MOB-14, 172 (Android Home list, no SDK), F-MOB-16 (phone camera and microphone), F-MOB-17 (Android Keystore key), F-MOB-127 (WireGuard through the NDK), F-MOB-151 (live wave from MediaCodec), F-MOB-21 (iPhone, needs an Apple developer account), F-MOB-173 (the phone keeping a partial upload).
* **Parked, needs a decision or a core change that is not mine:** F-MOB-10 and F-MOB-19 and F-MOB-49 and F-MOB-73 (partial rows whose PARKED word marks the part that needs a phone), F-MOB-18 and F-MOB-20 (the home gate, decided in D-OWN-01 and D-OWN-02 but a listening WireGuard port on a computer, not written), F-MOB-29 (Store apps wait for the client split), F-MOB-170 (a picture needs a size rule and an encoder decision), F-MOB-174 (ranged reads in the files facet are the owner's call), F-MOB-175 (the computer's Home through the apps module, judged on a phone), F-MOB-11 and F-MOB-12 (a second radio sender is only a bandwidth saving, D-MOBPARK-1), F-MOB-153 (the owner said it is not needed).
* **Looked at and left:** resume of an UPLOAD (F-MOB-173) has a protocol part, but the computer holds an upload in memory and saves it through the change book at the end, so a resume needs a partial store on the computer first: a core change, not a message.

## 19. Talking to agents of paired computers and the owner's inbox of questions (2026-12-18, F-MOB-190..199, EXPERIMENTAL)

* **Goal.** (a) From the phone the person talks to the MASTER and the SLAVE agents of paired computers, either from a feature (a row or feature screen: the question names its row id) or by a plain question. (b) ONE inbox of what agents wait on, the same on the phone and on the computer's Home ("N waiting for you"). A reply goes back to the asking agent as one `agents.tell`.
* **Nothing new on the wire.** The inbox is a merge of the existing `mobile.waiting` answers of each paired computer; the reply and the question are the existing `agents.tell` under `work.answer`. The code is the module `iyakki-mobile-apps::inbox` (pure: no I/O, no clock). Every call stays additive, permissioned by the device's scope and logged by the computer by names only (never the text).
* **What the phone may answer.** Only a QUESTION (an agent asked and no card exists). Approval cards, blocked runs, vault, key and update cards stay at the machine: they are counted ("2 only at the computer") and the phone says where to answer; `agents.answer` keeps its own separate approve scope and the inbox never builds it.
* **Roles.** A computer is a master, a slave (the fleet calls it a host) or alone. The label travels with the computer's name ("Study (master) · title"). How the phone learns the role is the read-only call `mobile.fleet_role` (F-MOB-194, planned, additive).
* **From a feature.** The text is `About F-AREA-N: question`; an id that is not of that shape is refused so the phone cannot type a line that looks like an instruction. Starting a new run from the phone stays not offered.
* **Double tap and retries.** One question is answered once while a reply is on its way; a refused reply may be sent again.
* **Steps.** Built with fakes (F-MOB-190..193). Built later the same day over fakes: the role call (194), the computer's Home line (196) and a slave's questions in the master's inbox (198). Planned: phone screens (195), notice Reply through the same outbox (197), the owner's phone run (199).
* **The role call (F-MOB-194).** `mobile.fleet_role` (work.read, no argument) answers one word: `master`, `slave` or `none` (the fleet's `host` is a slave; an unknown word is `none`). A port that cannot say answers unavailable and the phone shows no label. Open: the real port reading the fleet work role file in the running core.
* **One sentence (F-MOB-196).** `iyakki_ui_sdk::agentinbox::waiting_phrase` and `waiting_counts` are the single sentence and count; the phone's inbox, the launcher's Home button (`HomeData::waiting_line`) and the shell use them, so the phone and the computer's Home never disagree. Open: the shell filling the Home from the live agent list.
* **Slave questions in the master's inbox (F-MOB-198).** The phone pairs ONE computer, the master. A slave's question is named `run@host` in the master's list (`inbox::merge_fleet`, `split_route`); the reply is the same `agents.tell` to the master, which forwards by the route. Host names lose at signs and control characters so a route cannot be forged; the audit keeps names only. Open: the master reading a slave's waiting list from the fleet work ledger and forwarding the tell (an additive fleet work API addition, names only for the phone).
* **The owner's phone run must check:** two paired computers (one master, one slave); a question waiting on each shows once in the one Questions list with the computer's name; the count equals the Home line on the computer; a reply is delivered once even with a double tap and the agent answers; an approval, a vault, a key and an update card show only as "only at the computer" and offer no reply; a device without the answer scope says so in words; a question from a feature names its row; the audit on the computer lists the call names and run ids and no message text.
* **The screens (F-MOB-195) and the notice Reply (F-MOB-197), built later the same day over fakes.** `questions_app::QuestionsApp` is an SDK app over a small trait `QuestionsNet` (ask the computers, send a call, take its outcome); `MemQuestionsNet` is the fake, serving through the real wire and scope check. Screens: Questions (one list over all computers with name and role; `Only at the computer` lines are plain text with no button), Reply (one field, Send; an empty reply, a refusal and a double tap are handled in words), Agents (waiting first) and Ask (an optional feature id, else a plain question). `inbox::notice_reply` and the shared `Outbox` give the notices' Reply the same once-only send. The phone's real `QuestionsNet` over `RemoteAgents`, the page glue and the Java RemoteInput call are not written.
* **Overlap with the tile lane (`next/mobile-workspace-feature-browser`: `shell_app.rs`, `browse_app.rs`, `screens.rs`, `PhoneView::with_tiles`).** This lane did not merge that branch. `questions_app.rs` keeps a private copy of the small drawing helpers (`header`, `rows_list`, `wrap`) shaped like that lane's `screens.rs`; action numbers are its own (1 to 6 and 16 onward). To merge: add a tile "Questions" (and "Agents", the same app on its second screen) to `PhoneShell`'s menu, give the app an action base like `BrowseApp`, replace the private helpers by `screens::*`, and hand it a `RemoteQuestionsNet` built over the same `Shared` link as `RemoteAgents`. The `PhoneShell` menu constants (`TILES`, `A_MENU`) are the only lines both lanes touch.
