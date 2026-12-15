# Post-quantum TLS plan (owner request 2026-12-07)

Owner: "For self signed / https can we look at post quantum" and "Add support in browser too". This plan says what is at risk, what we change first, what we leave for later, how a person sees it, and how each step is proven. Decisions are D-PQ-1 to D-PQ-6 in `ALPHA-8-DECISIONS.md`; rows are `F-PQ-01` to `F-PQ-05` in `FEATURES.md`.

## 1. Threat in one paragraph

An attacker who records encrypted traffic today can decrypt it later if a large quantum computer breaks the key exchange ("harvest now, decrypt later"). So **key exchange is the urgent part**: it protects every byte of a session, and a recording made now stays readable for years. **Signatures** (the certificate, the pin) only matter while the connection is being made: a forged signature cannot be applied to a recording after the fact. For our paired and pinned self-signed certificates the fingerprint pin is the trust anchor, so signature migration can wait for stable library support. The hybrid group **X25519MLKEM768** (X25519 plus ML-KEM-768, draft-ietf-tls-ecdhe-mlkem, published as RFC 10024; check the number before quoting it outside this file) keeps today's security if ML-KEM turns out weak and adds post-quantum security if X25519 is broken.

## 2. Scope: every TLS endpoint we run or call

| Endpoint | Code | Side | TLS library now | After step 1 |
|---|---|---|---|---|
| Relay (mailbox server run by the owner) | `iyakki-relay` | server | rustls 0.23, ring | **aws-lc-rs, hybrid first (done in this lane, measured below)** |
| Remote access page and client page (HTTPS, self-signed, pinned) | `iyakki-remote` | server | rustls, ring, rcgen (ring) | same switch, next |
| Mobile / connector client connection | `iyakki-connect` | client and server | rustls, ring | same switch |
| Device to device link, fleet channel | `iyakki-link` | both | rustls, ring | same switch |
| Audio link | `iyakki-audiolink` | both | rustls, ring | same switch |
| Agent services (certificates for its own pages) | `iyakki-agent` | server | rustls, ring, rcgen | same switch |
| Proxy and reader fetch (HTTPS upstream) | `iyakki-proxy` (ureq + rustls) | client | rustls, ring | same switch; ureq follows the rustls provider that is installed |
| Network scan probes, SFTP host key checks | `iyakki-netscan`, `iyakki-sshfs` | client | rustls, ring | same switch (sshfs only uses TLS for its test certificates and signature helpers; SSH key exchange is a separate topic, see section 9) |
| Share FTPS (F-SDK-9986, designed, parked) | future | server | none yet | **build it on the aws-lc-rs provider from the start** |
| Cloud route certificates (tenant domains, F-CLOUD rows) | cloud plan | server | rustls or an ingress | the ingress or rustls provider must offer the hybrid; checked with the same `openssl s_client` test |
| The browser's full engine (WPE WebKit through libsoup and glib-networking) | `iyakki-webview`, Buildroot | client | OpenSSL 3.6.2 (see section 7) | already has the hybrid in the package; to be proven on the engine |
| The in-house reader engine (`iyakki-web`) | `iyakki-proxy` | client | rustls | same as the proxy row |

SSH (sshfs, git over SSH) is not TLS; its hybrid key exchange (`mlkem768x25519-sha256`, `sntrup761x25519-sha512`) is a separate item and is listed only so it is not forgotten.

## 3. Decision proposal

1. **Hybrid X25519MLKEM768 first, through the aws-lc-rs provider of rustls (D-PQ-1).** The ring provider has no ML-KEM. rustls 0.23.48 deprecates `rustls::crypto::ring::default_provider()` for exactly that reason and makes X25519MLKEM768 the first preference of the aws-lc-rs provider whatever features are set. In the locked 0.23.45 the feature `prefer-post-quantum` gives the same order; the lane uses the features `aws-lc-rs` and `prefer-post-quantum` so both versions behave the same. A side effect worth knowing: moving to rustls 0.23.48 or later with ring in place would add deprecation warnings in every crate (the gate wants zero warnings), so the provider switch is needed anyway.
2. **Licence (checked).** aws-lc-rs 1.18.2: `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause ...`; aws-lc-sys 0.46.0: `ISC AND (Apache-2.0 OR ISC)`. All are permissive and every term is already in the allow list of `deny.toml`; `cargo deny check licenses` reports `licenses ok` with the dependency added. New build-only crates in the lock: `cmake`, `dunce`, `fs_extra` and `pkg-config` (permissive, build scripts of aws-lc-sys; cmake is only used when the C compiler path fails, the lane builds used the C compiler path). The C and assembly code of AWS-LC is compiled into the program (a forked BoringSSL / OpenSSL lineage, with its own licence files that the legal collection must ship: see F-PQ-01 notes).
3. **Cross-build cost (measured, `iyakki-relay`, device profile, cold target folder, build host with gcc and no cmake):**

| Target | Before (ring) | After (aws-lc-rs) | Difference | Build time before, after |
|---|---|---|---|---|
| x86_64-unknown-linux-musl | 1,926,088 bytes | 4,027,560 bytes | +2,101,472 bytes (+109 %) | 15.0 s, 28.4 s (cargo "Finished" line) |
| aarch64-unknown-linux-musl (Buildroot toolchain at `/mnt/iyakki-build/rpi/tc`, flags of `dist/rpi/build-pi-programs.sh`) | 1,593,720 bytes | 2,802,272 bytes | +1,208,552 bytes (+76 %) | 12.2 s, 27.6 s |

Both targets build cleanly with the plain C compiler: no cmake, clang, Go or NASM was needed. The size is the cost for each program that links it: about 1.2 to 2.1 MB. The device image holds several programs that use rustls, but they are mostly one program (the agent or core) plus the relay and connector; the image-size rule of the owner ("desktop images may grow a few MB") covers it. When several crates move, one shared provider crate (or one `iyakki-tls` module) must be linked once per program, not once per crate. The effect on the whole image is measured when the second crate moves (F-PQ-01).
4. **Fallback, only if aws-lc-rs stops building on a target:** a pure-Rust hybrid group on the ring provider, built from the RustCrypto `ml-kem` crate (MIT/Apache-2.0) and ring's X25519, plugged into rustls as a custom `SupportedKxGroup`. Risks: our own glue code around key shares (concatenation order, the draft's byte layout, HelloRetryRequest behaviour) is security-critical and unreviewed; `ml-kem` has had no independent audit comparable to AWS-LC; we would own constant-time questions. We take it only if aws-lc-rs fails, and then with interop tests against OpenSSL 3.5 and a public test host. Not needed today: both targets build.
5. **Signatures and certificates later (D-PQ-3).** Keep the pinned ed25519 / ECDSA self-signed certificates. Add ML-DSA or composite certificates behind a feature when **rustls-webpki and rustls both accept an ML-DSA signature scheme in a stable (non-experimental) release and OpenSSL 3.5 `s_client` verifies the same certificate**. Trigger to re-check: each rustls minor release note and the quarterly beta-plan review. Browsers do not accept ML-DSA web certificates yet, so a public certificate is not possible now anyway. Row F-PQ-05 is parked with this trigger.

## 4. How a person sees it

* **Settings, Security page**, one line per endpoint: `Post-quantum key exchange: on` or `off` (and `not offered by the other side` for the last connection that fell back). Names only: "Relay", "Remote access", "Connector", "Share (FTPS)", "Browser".
* **Chat tools:** `security_pq_status` (read only, free): lists each endpoint, whether the hybrid group is offered, and the last negotiated group name per endpoint. `security_pq_set` (asks, one card): turns the hybrid offer on or off for one endpoint. Off exists only to test or to work around a broken peer; default is on.
* **Audit:** when a connection that offered the hybrid ends up on a classical group, one line "pq fallback: <endpoint name>, group <group name>" (names only: no address, no certificate, no key, no peer name beyond the configured endpoint name). A connection that negotiated the hybrid logs nothing extra (the status call reads it).

## 5. Fallback rules

* The hybrid is **offered, never required**. The client lists it first, the server decides. A server without it picks X25519 (the unit tests prove this against a server restricted to X25519, and the plain ring build proves a hybrid-only client fails against a classical-only server, so offering both is the right shape).
* We never break a connection because the other side lacks the hybrid. The only refusal is the one the person sets in the future (a "require post-quantum" switch is not planned).
* Downgrade is audited (section 4), not blocked. A man in the middle that strips the hybrid share cannot be told from a server that lacks it; the hybrid is not a pin. The pin and the certificate still authenticate the peer.
* A key exchange group name is public information; keys and shares are never logged.

## 6. Testing

1. **In process (done for the relay):** a rustls server and a rustls client, both on the aws-lc-rs provider, run a full handshake in memory and the client reads `negotiated_key_exchange_group()`: `X25519MLKEM768`. Three fallback pairs: client without hybrid to our server, hybrid client to a server without hybrid, neither with it: all connect with `X25519`.
2. **Real program, real second implementation (done, manual):** the musl `iyakki-relay` binary served a self-signed certificate on 127.0.0.1; `openssl s_client -groups X25519MLKEM768 -tls1_3` (OpenSSL 3.5.5) printed `Negotiated TLS1.3 group: X25519MLKEM768`. The same test against the old ring build ended in `alert handshake failure` for a hybrid-only client (proof that the old build could not do it) and worked with `-groups X25519`.
3. **Public test host:** only with the person's go-ahead (it sends a connection to a third party). Candidate: any server that advertises the hybrid (Cloudflare's test hostnames). Not run.
4. **Per crate:** each crate that moves gets the same pair of tests behind its own test seam (see F-PQ-01 for the order).

## 7. The browser (full engine)

* The full engine is WPE WebKit 2.50.5 in Buildroot 2026.02.3 (`dist/buildroot/configs/iyakki_web.fragment`). Its network process uses libsoup 3.6.6, which uses GIO TLS from **glib-networking 2.76.0**. In the web fragment `BR2_PACKAGE_GLIB_NETWORKING=y` is set directly; `BR2_PACKAGE_LIBSOUP3_SSL` is not set in the generated configuration of the web build, so GnuTLS is not selected and glib-networking is built with `-Dopenssl=enabled`, `-Dgnutls=disabled` (`glib-networking.mk`: GnuTLS is used only when `BR2_PACKAGE_GNUTLS=y`). The OpenSSL is **libopenssl 3.6.2**.
* OpenSSL 3.5 and newer send a key share for X25519MLKEM768 by default (first in the default group list), so with 3.6.2 the engine's TLS client is expected to offer and negotiate the hybrid **with no Buildroot change**, provided glib-networking 2.76.0 does not set its own group list. That last point is **not yet verified** (the source of glib-networking is not in this tree; we did not download it).
* If a later image selects GnuTLS (for example when libsoup's SSL option is turned on), GnuTLS 3.8.13 is packaged by Buildroot; GnuTLS supports the hybrid from 3.8.9 only when built with leancrypto and with the group in the priority string, which Buildroot does not do. That image would **not** offer the hybrid. Rule for the image build: a check in `dist/buildroot` that `BR2_PACKAGE_GNUTLS` is not set in the web image (F-PQ-02).
* How to verify from the engine: (1) local first: run a local TLS server that prints the negotiated group (`openssl s_server -groups X25519MLKEM768:X25519 -cert c.pem -key k.pem -accept 8443 -www`, plus `-msgfile` or the `Negotiated TLS1.3 group` line of a test client) and load `https://localhost:8443/` in the engine with the self-signed certificate allowed by the test harness; the server log shows the group the engine's client offered; (2) then, only with the person's go-ahead, load a public page that reports the negotiated group.
* The reader engine (`iyakki-web`) and the proxy go through rustls and follow the Rust part of this plan.

## 8. Beta fit

* Alpha.15: relay on aws-lc-rs (this lane), plan, rows, decisions.
* Beta gate candidate: every server we run offers the hybrid (relay, remote access, connector, link), the Settings line and the two chat tools exist, and the browser check of section 7 has run once on real hardware (Manual `passed`).
* After beta: client side of the Rust crates (proxy, netscan), Share FTPS built on the same provider, certificates (F-PQ-05) when the trigger fires.

## 9. Out of scope here

SSH key exchange (separate row to add when the sshfs server is looked at), disk encryption and vault keys (symmetric and already quantum-tolerant at 256 bits), update signatures (Ed25519 manifests: signature migration, same trigger as F-PQ-05, and they do not protect secrecy).

## Status after lane pq2 (alpha.15)

* One shared provider crate `iyakki-tlsprov`; relay, remote access, link, audio link, connector, proxy, netscan and the agent endpoints offer the hybrid first. Not switched, with reasons: `iyakki-sshfs` FTPS (TLS 1.2 only) and the camera client (cannot read a large hello). Each crate has a fake-run in-memory negotiation test; there is no real-peer run except the relay OpenSSL interop above.
* F-PQ-04: every accepted connection of a core endpoint writes `tls.group` (names only); a client that offered the hybrid and ended elsewhere adds `downgrade=yes`.
* F-PQ-03: Settings Security page and the chat tools `security_pq_status` and `security_pq_set` over the additive core facet `pq_security`. The status covers the core program only.

## 10. SSH: key exchange and signature keys (added 2026-12-07)

Correction to an earlier line in this plan: OpenSSH now has a post-quantum **signature** key type. The owner pointed at `ssh-keygen -t mldsa44-ed25519` (ML-DSA-44 plus Ed25519 together, so it is safe if either one holds). Secondary coverage (Help Net Security, July and October 2026) says OpenSSH 10.4 added it as experimental and 10.6 enabled it, and that keys made by the experimental 10.4/10.5 code must be regenerated. The algorithm name differs between the IETF drafts (`ssh-mldsa44-ed25519@openssh.com` in draft-miller-sshm-mldsa44-ed25519-composite-sigs, a shorter name in the SSHM working-group drafts): confirm the exact name against the OpenSSH release notes and the `ssh-keygen` man page of the version in use. It is still a draft standard.

* **Key exchange** (what protects recorded sessions): `mlkem768x25519-sha256` and `sntrup761x25519-sha512`. The PC's OpenSSH 10.2 offers both. Dropbear 2026.91 in the image lists post-quantum key exchange in its CHANGES; whether the image build enables it is to be checked on a real connection. The Gitea server does not offer it (every push prints the warning).
* **Signature keys** (host and user keys): need OpenSSH 10.6 or newer on BOTH sides. This PC has 10.2 (`ssh -Q key` lists no ML-DSA type), so it cannot be tried here yet. The image uses Dropbear, which has no ML-DSA signature type that we know of.
* **Order, after the alpha.15 gate:** (1) confirm the key exchange on a real Dropbear connection and show it on the Security page; (2) when a machine with OpenSSH 10.6 is at hand, generate a `mldsa44-ed25519` test key, log in with it to a 10.6 server, and record the run (Test only rises on a real run); (3) decide whether the image keeps Dropbear (classical signatures) or adds OpenSSH (licence BSD, larger); (4) our pairing and update signatures stay Ed25519 for now (F-PQ-05).
* Until then: `ed25519` keys stay the default we generate and document.

Sources: https://helpnetsecurity.com/2026/10/07/openssh-10-6-released, https://www.helpnetsecurity.com/2026/07/06/openssh-10-4-released/, https://datatracker.ietf.org/doc/draft-miller-sshm-mldsa44-ed25519-composite-sigs/
