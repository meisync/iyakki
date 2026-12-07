# OpenVPN static build (test build, now also the separate release asset)

## Update 2026-12-05: separate GitHub release asset (owner decision, ALPHA-8-DECISIONS.md)
The same binary (SHA-256 `0fc4f9e7217d77397fcb6b863de0a2195f80166c8045a4a5b57a07f47b5ab60e`) is the asset of a separate GitHub release of the
project repository, tag `tools-openvpn-2.6.23`, title `OpenVPN 2.6.23 for IYAKKI (separate download)`. It is NOT in the image, NOT in `install.sh`:
IYAKKI's default for `vpn.openvpn_download` on x86_64 is `https://github.com/meisync/iyakki/releases/download/tools-openvpn-2.6.23/openvpn-2.6.23-x86_64-linux-musl <sha256>`
(`iyakki-agent::clis_sources::OPENVPN_DEFAULT`), used only when the setting is empty; aarch64 keeps "no download address yet". The click shows the
address, the licence and that the source is in the same release before anything is fetched; the setting still overrides; https only.
* Assembly: `sh dist/release/openvpn-asset.sh --build ~/iyakki-work/openvpn-static --sources ~/iyakki-work/openvpn-sources --out ~/iyakki-work/openvpn-release`
  (test: `sh dist/release/test-openvpn-asset.sh`). It writes `tools-openvpn-2.6.23/`: the binary `openvpn-2.6.23-x86_64-linux-musl`, the three source
  archives (openvpn, openssl, libcap-ng; fetched only from the vendors' own sites into the sources folder when missing, hash-pinned, never committed),
  `openvpn-2.6.23.tar.gz.asc`, `build.sh`, `SOURCES.txt`, the licence texts, `NOTICE.txt` (the GPL source offer, three years), `SHA256SUMS` and
  `SHA256SUMS.sig` (ed25519, the downloads-manifest key, checked against `legal/downloads-manifest.pub`) and `RELEASE-NOTES.md`. Nothing is uploaded or published by it.
* Publishing is the owner's step with the Sunday release work (commands in the lane report). Until it is published the default address answers 404 and the click installs nothing.
* Still to do: an aarch64 build (same recipe with the aarch64 musl toolchain, a second asset and a second default).


## What this is
IYAKKI is a musl system with no OpenVPN in the image, and the OpenVPN project publishes no static or musl build, so the
`cli:openvpn` download (`vpn.openvpn_download`, see `legal/downloads.txt`) has nothing to point at. To let the owner test the
Settings VPN page with a real OpenVPN profile on 2026-12-04, a static x86_64 OpenVPN was built from the vendor's official
sources with the image's own Buildroot musl toolchain and given to ONE machine (the owner's Lenovo). It is never put in an image,
a pack or a release asset (rule: third-party tools are downloaded from the vendor at the person's request, never shipped).
Licence: OpenVPN 2.6 GPL-2.0-only with the OpenSSL linking exception; OpenSSL 3.5 Apache-2.0; libcap-ng 0.8.5 LGPL-2.1 (static).
The source offer (URLs, SHA-256, the build script) is `SOURCES.txt` and `build.sh` next to the binary; the licence texts sit
beside them. The folder is under `~/iyakki-work/openvpn-static/` on the build PC.

## Sources (all verified)
| Part | Version | SHA-256 | Check |
|---|---|---|---|
| OpenVPN | 2.6.23 (`https://swupdate.openvpn.net/community/releases/openvpn-2.6.23.tar.gz`) | `4041c709162bec1325abf5aa8cf27a255cc477c634b15ee310411c701fc40a96` | GPG signature good (key F554 A368 7412 CFFE BDEF E0A3 12F5 F7B4 2F2B 01E7, from keys.openpgp.org) |
| OpenSSL | 3.5.10 (GitHub release of the OpenSSL project) | `809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03` | equals the release's own `.sha256` file |
| libcap-ng | 0.8.5 (`people.redhat.com/sgrubb/libcap-ng/`) | `3ba5294d1cbdfa98afaacfbc00b6af9ed2b83e8a21817185dfd844cc8c7ac6ff` | no signature published; hash recorded at first download |

OpenVPN 2.6 needs libcap-ng on Linux (configure fails without it), so it was built as a static library too.

## Recipe (in a neutral path, `/mnt/iyakki-build/src/openvpn-static`, one build at a time under the cargo lock)
Toolchain: `target/buildroot-*/host/bin/x86_64-buildroot-linux-musl-gcc` (gcc 14.3.0). Flags carry
`-ffile-prefix-map=<work dir>=/build -Os`.
1. OpenSSL: `./Configure linux-x86_64 no-shared no-dso no-tests no-docs no-engine no-afalgeng -static --prefix=P --openssldir=/etc/ssl --libdir=lib --cross-compile-prefix=x86_64-buildroot-linux-musl-`; `make build_libs`; `make install_dev`.
2. libcap-ng: `./configure --host=x86_64-buildroot-linux-musl --prefix=P --enable-static --disable-shared --without-python --without-python3`; make; install.
3. OpenVPN: `./configure --host=x86_64-buildroot-linux-musl --enable-static --disable-shared --disable-plugins --disable-lz4 --disable-lzo --disable-dco --disable-systemd --disable-debug --disable-man --disable-unit-tests --disable-plugin-auth-pam --disable-plugin-down-root --with-crypto-library=openssl` (with `OPENSSL_CFLAGS/LIBS` and `PKG_CONFIG_PATH` at P), then `make LDFLAGS=-all-static`.
   Gotchas: configure refuses CFLAGS/LDFLAGS given as make variables mixed with its own (pass them as environment values); plain `-static` is swallowed by libtool and leaves a dynamic musl binary, `-all-static` is needed.
4. `x86_64-buildroot-linux-musl-strip`.
Compression is off on purpose (the profile importer refuses `compress` and `comp-lzo`).

## Checks (on the build PC)
* `file`: ELF 64-bit LSB executable, x86-64, statically linked, stripped; `ldd`: not a dynamic executable.
* Size 5479672 bytes; SHA-256 `0fc4f9e7217d77397fcb6b863de0a2195f80166c8045a4a5b57a07f47b5ab60e`.
* `--version`: OpenVPN 2.6.23 [SSL (OpenSSL)] [EPOLL] [MH/PKTINFO] [AEAD], OpenSSL 3.5.10.
* `--show-ciphers` lists AES-128-GCM, AES-256-GCM, CHACHA20-POLY1305; `--show-digests` lists SHA256.
* `--test-crypto --secret <key from --genkey secret> --cipher AES-256-CBC --auth SHA256` and `--cipher AES-256-GCM --auth none`: "crypto self-test mode SUCCEEDED".
* `dist/release/personal-scan.sh openvpn`: ok. Not tested: a real tunnel (needs TUN and a server; that is the owner's test).

## Where it goes on the device
The VPN code starts `svc.clis.bin_dir().join("openvpn")` (`crates/iyakki-agent/src/vpn_mgr.rs`), and the CLI manager root is
`<data>/cli`, so the path is **`/var/lib/iyakki/cli/bin/openvpn`**, owner root, mode 0755 (the folder `/var/lib/iyakki/cli/bin`
must exist, mode 0755). The agent only needs the file to be a regular executable file. The Settings Agents entry reads
`state.json` and will still show "not installed" because the file was placed by hand; the VPN page does not use that state.
Place it by the dev route (patch/files push) after the owner agrees. The run flags stay `--script-security 0 --route-noexec --ifconfig-noexec --auth-nocache`.

## Follow-up
Q-OPENVPN-BUILD-ROUTE in WORK-QUEUE.md: the route for people is a person-click download of a vendor build, or an on-device
build from the pinned vendor sources in an isolated k3s pod (docs/development/AV-ADDON-K3S-BUILD.md). Until then `vpn.openvpn_download` has no honest built-in address.
