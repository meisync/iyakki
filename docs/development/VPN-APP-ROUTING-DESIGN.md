# VPN per app and per domain (design, 2026-12-04)

Owner question: can one VPN, or a group of VPNs, be set for just an app, with a list of domain or URL filters, or be global for all network calls?

## Today
One system-wide VPN profile (WireGuard in-house, OpenVPN by the person's own download) with a kill switch (docs/development/VPN-CONNECTOR-PLAN.md). No policy routing (the aarch64 kernel lacks it), so the operating system cannot route one app one way and another app another way.

## Where the rule lives
Every IYAKKI app and the assistant's HTTP tools reach the network through the core's egress (`iyakki-proxy`, with a host allow-list). The browser engine can be pointed at a local proxy of the core. So the choice of route is made in the core, per connection.

## Model
* **VPN profile**: as today.
* **VPN group**: an ordered list of profiles (first healthy one wins: failover) or a named single profile.
* **Route rule**: `app id (or *) + host pattern (exact, *.suffix) + optional URL path pattern (only for requests the core itself makes) -> direct | profile | group`, evaluated top to bottom; the last rule is the default.
* **Global mode** is one rule: `* + * -> group G`.
* **Kill switch per rule**: if the target VPN is down the connection FAILS; it never falls back to direct.

## Mechanism (no policy routing)
The VPN interface gets its own default route with a HIGH metric (for example 900): normal traffic keeps using Ethernet or Wi-Fi (lower metric). The core binds the sockets of matching connections to the VPN interface (`SO_BINDTODEVICE`, the core has the capability), so only they use the tunnel. DNS for a matching rule is resolved through the tunnel (no leak).

## Limits
* The browser engine's HTTPS pages show the proxy only the host (CONNECT), so URL path filters apply only to requests the core makes itself (assistant tools, app HTTP calls).
* Programs outside the core (k3s pods, `ssh`, system tools) follow the system route: only the global VPN covers them.
* Needs the VPN lane's profile import and connect to work first (KI-3971).

## UI and tools
A Settings > VPN page listing groups and rules with a test field ('which route would this URL take'), a chat tool each to read and to change rules (changes ask), audit lines per rule change (names, never keys).
