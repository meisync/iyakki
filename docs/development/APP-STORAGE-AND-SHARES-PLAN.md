# Per-app storage, easy removal, and sharing a build volume as a network drive (plan, owner ideas 2026-11-27)

Nothing here is built. It is what the owner asked for on 2026-11-27, with what already exists and what is missing, so rows and order are clear.

## 1. A network drive for a compressed build volume

**Idea.** Builds write to a volume claim on a compressed disk (the Lenovo's k3s storage, or `/mnt/iyakki-build` here: btrfs, zstd). IYAKKI exposes that folder as a drive the person or another machine can mount.

**What exists.** The shared-folder server (`sharedsite.rs`, F-SHARE-01 to 13): one in-house HTTP server per share, secret link or password or local-network-only, expiry, read-only by default, uploads behind their own switch, path safety (no `..`, no links out), a Settings page and an IDE entry. It lists and downloads; a desktop cannot mount it as a drive.

**What is missing.**
- F-SHARE-14: a WebDAV mode of the same server (PROPFIND, GET with Range, HEAD, OPTIONS; PUT, MKCOL, DELETE, MOVE only when uploads are on) so Windows, macOS, Linux and the browser mount it as a drive. In-house code (no Samba, no GPL tools), same access modes, same path rules, read-only first.
- F-SHARE-15: share a folder of a developer volume claim (F-K8S-37 knows how to find it: a plain folder under the cluster's local-path storage, the claim and volume belong together). Read-only, only while no pod mounts the claim writable, switched off when the namespace is deleted, one approval card on the device, audited. This also covers most of what `kube pull` (F-K8S-38) was for.
- NFS and SMB stay out until someone needs them (kernel NFS server and Samba are GPL user-space; SMB is the best Windows experience, so it is the first to reconsider).

## 2. Every app has its own root folder

**Idea (owner).** Each app has its own root folder, an isolated file system for its data, with organised folders (photos, videos, audio, documents, downloads, ...), more secure; removing an app is easy, with or without its data.

**What exists.** Store apps have a data folder (`appdata/<kind>/<scope>/<name>`, `Store::app_data_dir`), snapshots and restore of it (`bundlesnap`), and a remove that can keep or delete the data (`RemoveOpts { delete_data }`, a typed confirmation for deleting). Built-in apps and the older tiles keep their data in the person's home or in files of their own, not in a root of their own; there is no standard folder layout; an app that reads the person's files does so through the files facet, not through a root of its own.

**What is missing (rows F-APPFS-01 to 04).**
1. **The root.** Every app (store, built-in, SDK, WASM tile, Linux app) is given one root folder, which is `/` for it: `photo`, `video`, `audio`, `document`, `download`, `cache`, `settings` (and `temp`, emptied at stop). The app never learns the real path. Its file calls go through the core to that root only (the files port of the SDK, the WASI preopen of a tile, a bind mount of a Linux app). Cross-app access only through a picker the person uses, or a share the person grants, each logged.
2. **Remove.** One action with two buttons: "Remove, keep my data" (the root stays under a retention list in Settings with its size per folder, restorable on reinstall, deletable later) and "Remove and delete my data" (typed confirmation as today, the size shown first, an export offered first). The core removes the root as a whole; nothing the app made is left outside it.
3. **Quotas and views.** A size limit per app and per folder, the usage page shows who uses what, and "Pictures", "Videos", "Audio" and "Documents" views in Files that gather the person's own across apps through the core (read through the same grants).
4. **Migration.** Today's app data is moved into the layout by a migration step with a snapshot first (F-CORE-25 and F-CORE-32 already run migrations with rollback), and apps that keep data elsewhere are listed with what they need.

5. **The person's home too (F-APPFS-05, owner 2026-11-27).** The person's own home on IYAKKI OS gets the same standard folders, made with the account and checked at every sign-in; apps' roots and the person's folders use the same names. Today `/home/<name>` has Pictures, Videos, Stories and Workspaces made on first use only.

6. **Storage mode per app (F-APPFS-06, owner 2026-11-27).** One folder per app in the person's home (`~/.data/<appid>/`); the app's manifest chooses plain, encrypted, compressed or both. Encrypted reuses `iyakki-enchome` (a container per app, in-house dm-crypt, ext4, key wrapped by the sign-in secret, mounted lazily at first use). Compressed needs btrfs with zstd in the kernel (not there today: the configs have ext4, dm-crypt, overlayfs, squashfs-zstd and zram), or compression inside the files port for apps that use it. The container's size is the quota; remove with data deletes one file. Cost not measured: loop and dm-crypt per app, the loop limit, mounts at sign-in.

**Layout (owner 2026-11-27):** `<home>/.data/<appid>/photo|video|audio|document|download|...`. The folder is hidden (a dot name), so Files and the shared-folder server, which hide dot names, never list it by accident; the gathered views (F-APPFS-03) and the person's own picker reach it through the core. The container of an encrypted or compressed app (F-APPFS-06) is mounted on that same path.

**Rules kept.** Everything through the core (no app touches Linux directly); every change asks; every switch has a chat tool (`app_data_status` free, `app_remove` asking, `app_data_delete` asking with the typed word); build the code ourselves.

## 3. Order

1. F-SHARE-14 (WebDAV mode) and F-SHARE-15 (share a build volume): small, on a server that exists.
2. F-APPFS-01 (the root) for new SDK apps and WASM tiles first (they already reach files only through ports), then store apps, then the older tiles as they move onto the SDK.
3. F-APPFS-02 (remove with or without data) on top of what the store already has.
4. F-APPFS-03 and 04 (quotas, views, migration).
