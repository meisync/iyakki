# Updates from GitHub Releases (F-UPD-37, D-GH-UPDATE-1)

A computer can take system updates from the releases of a GitHub repository (default `meisync/iyakki`; the address is a setting). It is
off until the person switches it on (Settings or the chat tool `github_update_set`).

## Flow

1. The daily check (F-UPD-04) also asks the release list of the repository (through the core's one network door). It downloads the list,
   `SHA256SUMS` and `SHA256SUMS.sig`, and nothing else.
2. `SHA256SUMS` must verify with `SHA256SUMS.sig` against the downloads-manifest public key built into the program
   (`legal/downloads-manifest.pub`, the key `stage-release.sh` signs with). Missing or wrong: the release is refused, nothing more is
   downloaded, one sentence and one audit line (`github-update.log` in the data folder).
3. A release newer than the installed version becomes one inbox notice, "IYAKKI VERSION is available", that opens Settings -> System
   update.
4. There the existing review card (F-UPD-19) is the approval (hard ask, never a session grant). For a GitHub release it also says what
   changes in groups (boot and system image / core and SDK), that data is kept, and whether a restart is needed. Only a part of the boot
   partition or the system image needs a machine restart; the computer never restarts by itself.
5. Apply is the existing path: plan, resumable download, every file checked against its SHA-256, hand-over to the update machinery, rollback.

## What a release carries for this path

Besides the images, a release may carry (all listed in the signed `SHA256SUMS`):

* `iyakki-VERSION-components-ARCH.json` (`ARCH` as in `uname -m`: `x86_64`, `aarch64`):
  `{"v":1,"release":{"version":"VERSION","variant":"pc"},"components":[ENTRY...]}`. An `ENTRY` is the entry of the component manifest
  (`compmanifest::Entry`: `component`, `version`, `sha256`, `size`, `requires`, `install_path`, optional `delta`, `channel`, `built_from`).
  Components: `kernel`, `boot`, `base`, `core`, `kernel-layer`. The SDK ships inside `core`/`base`.
* One asset `iyakki-blob-SHA256` per whole artifact (or delta) named by an entry; its file name is its own SHA-256.

Rules checked by the device: the components file and every blob it names must be in the signed `SHA256SUMS` with the same hash; a release
without a components file for this architecture is announced but has nothing to apply ("images only").

`dist/release/stage-release.sh --components DIR` copies such a folder into the staged assets (it checks every blob's name against its
content) so the checksums and the signature cover them.

`dist/release/build-components.sh --version V --arch A --layers DIR --out OUT` makes that folder from the finished layer files of a build
(files named `kernel`, `boot`, `base`, `core`, `kernel-layer`; the last needs `--kernel-layer-path`). Whole files only: `delta` is written empty
(F-UPD-38; deltas from the previous release are not made yet). It refuses other file names, empty layers and an install path in your data.

## Downloads and redirects

GitHub answers a release asset with a 302 to its download host. The small files and the blobs follow it (at most 5 hops, https only, only
`github.com`, `api.github.com` and `*.githubusercontent.com`); an `Authorization` or cookie header is never sent to another host, `Range` is kept.
A plan that would write into the data volume (`/var/lib/iyakki`, a home, a data disk) is refused: an update never touches your data.

## Not here

Apps stay packages signed by their publishers. A release may list the apps it was made with in `iyakki-VERSION-apps.json` (`{"v":1,"apps":[{"name":"calendar","version":"1.2.0"}]}`), staged with `--components` and covered by the signed `SHA256SUMS` (a file that differs, or a name that is not a plain app name, is refused). The review card names them; the same approval, after a good component install, hands the names to the store's own update path (`Store::update_named`): each installed app that has the listed version in the store is updated with the store's own checks; one that asks for new permissions, is pinned, is a driver, is not installed or is offered at another version is skipped and said. A release can never put an app on the computer that the store would not. A failed component install touches no app. From the chat tool (no signed-in person) the apps are not updated and it says so.

## Settings (F-UPD-39)

System update has "Look for IYAKKI updates on GitHub" (on/off, asks first) and "GitHub address" (owner/name); the older text page has the switch too (key h, asks first). Layers and patches (F-UPD-34/35) are listed on the same page: each layer, each patch applied, pending or not applied and why, and the history. After Review components the card has
"Update" and, only when a boot or system part changes, "Update and restart". The restart comes after a good install, through the same power door
as the Storage page (policy check, audit line `power.reboot`); a failed install never restarts.
