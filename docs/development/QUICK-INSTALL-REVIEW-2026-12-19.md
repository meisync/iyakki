# Quick install review, 2026-12-19

Lane `quick-install-review` (branch `next/fix-quick-install-review`, off `integration/dec20`). Device: MacBookPro14,1 (x86_64), image
0.1.0-beta.1 built 2026-12-17, read with the dev client (`dev state`, `files stat`, person-clicked installs). Tests ran on the M6 Mac.

## The two owner reports

| Report | Cause | Fix | Proof |
|---|---|---|---|
| Media player (ffmpeg): `Exec format error` | Every file of the unpacked folder was 0 bytes (`files stat`), the other tools were whole: the unpack was never flushed and the stuck boot cut the delayed writes. The URL (`ffmpeg-release-amd64-static`), the MD5 check and the architecture choice were right (a fresh install after Remove gave a working 79.8 MB `v7.0.2-static`). The Setup step then trusted the record (`install_cli` returned the recorded version), so Retry only repeated the failing verify. | `usable_version` (recorded, in place, starts, answers its version) decides; otherwise the install runs again and the old folder goes. `damaged_check` names an empty, zero-filled or other-processor file. The unpacked tree, `state.json` and the Quick install markers are flushed (`sync_all`). | Unit tests on the M6 (red/green not shown separately: written together with the fix). Not run on a device with the fix. |
| Browser audio and video, build it here: `unavailable: this core does not serve this call` | The Store is a separate program from the core. It wrote the request marker through the free call `avbuild_write_request`, which the program's handle does not forward (quiet default). | `AvBuildFacet::request_build`, served by the core for the signed-in account (`CoreAvBuild`), written in the core's data folder; the old call is the fallback for a program that holds the agent itself. | Unit test of the writer; the wire code is generated/hand-written and compiles; no real socket run. |

Found on the way: DuckDB failed on the MacBook (`module 'duckdb' has no attribute '__version__'`): the program was `bin/duckdb.py` and shadowed the package it imports (KI-47002; fixed, test installs the real writer and runs it with a stand-in package elsewhere).

## Review of the catalogue programs (code)

| Item | URL / architecture | Checksum | Verify matches what is installed | Retry after a bad earlier file | Remove | Finding |
|---|---|---|---|---|---|---|
| Node.js | `{node_dist}/{v}/node-{v}-linux-{node_arch}{node_libc}` (x64/arm64, musl build on musl) | vendor SHASUMS256 | version run on the linked program | now reinstalled when unusable | yes | none |
| Python 3 | `uv python install 3.12.16` (uv chooses the machine's build) | uv's own check; uv itself by SHA-256 file | `python3 --version` | now reinstalled when unusable | yes | the download of python-build-standalone is not checked by IYAKKI beyond uv |
| DuckDB | PyPI wheel (musl wheel pin 1.3.2) | pip `--require-hashes` when the signed list covers it | `duckdb --version` through the shim | now reinstalled when it does not answer | yes | KI-47002 shim name (fixed) |
| Claude Code | downloads.claude.ai `{cplatform}` | SHA-256 of the vendor manifest | `--version`; native build first, npm only on a fetch failure | reinstalled when unusable | yes | none |
| GitHub Copilot CLI | github.com releases, `copilot-linux{musl}-{x64\|arm64}` | SHA256SUMS.txt | `--version` | reinstalled when unusable | yes | musl arm64 refused in words (KI-9168) |
| Media player (ffmpeg) | johnvansickle.com `{arch}` = amd64 / arm64 (correct for both) | MD5 file of the same host only | `-version` on the linked program | KI-47001 (fixed) | yes | KI-47005: only MD5, no pin |
| Ollama (CLI route) | github.com releases `ollama-linux-{amd64\|arm64}.tar.zst` | sha256sum.txt | `--version`; glibc only, refused in words on musl | reinstalled when unusable | yes | none |

## Review of the cluster and other items (code reading, not run here)

| Group | Items | Source and architecture | Verify | Retry / Remove | Finding |
|---|---|---|---|---|---|
| Cluster pods | Elasticsearch, OpenSearch, Prometheus, ClickHouse, Graph DB, Gitea, Matrix, SeaweedFS, RustFS, Registry | one image each by tag AND digest of the multi-architecture index (amd64 and arm64 both served) | rollout and a read of the service before the marker | marker written with `sync_all` now; Remove exists for all 40 (F-INST-19) | none new; pod pulls were not run |
| Lemonade, Kokoro, Voice pack | Lemonade pod, Kokoro, Whisper + Kokoro | pod image plus model pulls through Lemonade | the model is listed as downloaded in Lemonade | marker is only the fallback when Lemonade does not answer | none new |
| GPU | Vulkan, NVIDIA, ROCm | vendor packages through pods | smoke pod | existing repair job | KI-45702 and KI-45703 are other lanes' |
| Browser add-on | audio and video libraries, full web engine package, yt-dlp | supplied package, build in a k3s Job (KI-47003 fixed), pinned store package, pinned yt-dlp SHA-256 | the libraries are read back; package signature and checksum | n/a | yt-dlp is a Python zipapp, so one file for both architectures |
| Hardware | Mac firmware, camera, firmware packs, Pi 5 firmware | from the person's own files or the vendor under a licence card | listed by the kernel after the load | marker | none new |
| Linux apps | Debian/Ubuntu sandbox, Linux windows, data science toolkit | pinned tables, fail closed while a pin is missing | self test | marker | none new |

## Setup cards on the MacBook (read from the screen, 2026-12-19)

| Card | State read | Facts read correctly | Clicked | Result |
|---|---|---|---|---|
| Node.js | Not installed | yes (45 MB, about a minute) | Install | installed, `v26.15.1`, verified |
| Python 3 | Not installed | yes | Install | installed, `v3.12.16`, verified |
| k3s | Running v1.37.3, update to 1.37.4 | yes | none (update not asked) | not touched |
| Media player (ffmpeg) | Failed (empty files) | yes, but Details has no Retry (KI-47004) | Remove, then Retry | installed, `v7.0.2-static`, 79.8 MB, verified |
| Video-site downloader (yt-dlp) | Not installed | yes | Install | installed, verified |
| DuckDB | Not installed | yes | Install | FAILED (KI-47002); stays failed until the fixed build |
| Claude Code, Copilot CLI | Installed, update offered | yes | none | not touched |
| Browser audio and video (build it here) | Not installed | not opened | none | the Install step is KI-47003 |
| Mac Wi-Fi/Bluetooth firmware, camera, hardware firmware | Installed | yes | none | not touched |
| Linux apps, Linux windows | Installed | yes | none | not touched |
| Data science toolkit | Not installed | yes | none | skipped (large) |
| Kokoro, Voice pack, Gitea, Matrix, Elasticsearch, OpenSearch, Prometheus, ClickHouse, Graph DB, SeaweedFS, RustFS, Registry, full web engine | Not installed | names and sizes read | none | skipped: need Lemonade, a vault password, a pod pull of 100 MB to 1 GB, or a consent card |

## What the lead has to do

Build the next image or layer from this branch (core, agent and Store change), push to the MacBook, then: Remove and Install DuckDB; press Install on the `build it here` card; leave a 0-byte file in a tool folder and press Retry on that card.
