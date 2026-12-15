# How an agent publishes an app to the private store and the device updates from it (proven 2026-12-01 on the Mac mini 2018)

Applies to tile apps, skills, tools, MCP servers, agent presets, templates, themes and extensions (a package, `docs/STORE.md`). A built-in SDK app lives in the UI program and
needs a rebuild and a live push instead (`docs/development/FAST-LOOP.md`).

## One-time setup (the person or the lead, once per device and store)

1. **The store.** A private store is a pod on a cluster (STORE, Settings, *Deploy a private store to k3s*; `docs/STORE.md`, section 13). Its NodePort can change after a
   redeploy: check the address before you add it.
2. **Add it on the device.** STORE, Settings, *Add a private store (check its key)*: name, address, then compare the key fingerprint on the screen with the one the store printed
   in its own log. Only if they are the same press *They match*. Select the store in the list and press *Publish here* so it is the default target.
3. **A publisher token.** The store administrator makes one per publisher (`POST /v1/publishers` with the administrator token, or `store-server publisher-add`); the token is
   shown once. Put it in the person's vault: Settings, Vault, *My vault*, *New secret*, name `store-token-<source id>` (the source id is `src<N>`, numbered in the order the
   catalogs were added; the Store settings and `iyakki dev list --all` show it), value the token. Never paste a token into a chat, a file, a log or a commit.

## Every time

1. The project folder must be INSIDE the AI IDE's workspace (a folder outside it is refused as "unreadable"). It holds `iyakki-app.json` (kind, name, version that only goes
   up, licence, title, summary, permissions as narrow as possible), the payload, `README.md` and `CHANGELOG.md`. See `docs/APP-AUTHORING.md`.
2. Ask the assistant (GitHub Copilot or Claude Code in the AI IDE) to call `store_validate` on the folder, then `store_publish` for it to the store. `store_validate` asks
   nothing; `store_publish` ALWAYS asks: the card names the store, the app, the version and the permissions. The person (or the lead on the owner's test machine) reads the card
   and presses *Allow once*. The assistant never sees the token: the core reads it from the vault.
3. Raise `version` and add a `CHANGELOG.md` line for the next version, publish again.
4. On the device: STORE, Settings, press `c` to check the catalogs; in Discover press `s` until the private store is shown; open the app, *Install*, read the review (every check
   should be green: matches the catalog, package intact, signature valid, chain of trust, not revoked, version rule) and confirm. For an update: Installed, filter to the app,
   *Update*, read the review, confirm. Do NOT press *Update all*: the list also holds vendor tools (Claude Code, Copilot CLI) that nobody asked to update.
5. Check with `iyakki dev list --all` (the version and the source). A package that asks for more than it did before shows the new permissions in the review.

## Rules

* One driver per device screen at a time. When something types a secret (the token, a password), nothing else may navigate or type on that screen: pause the other agents first.
* `iyakki dev files push` does not replace a file unless you add `--force`; `dev files pull` writes into the current folder (do not run it inside the repository).
* Publishing to a store shares the work with everyone who uses it: only publish what the person asked for, and say which store it went to.
* A test package left on a device or in a store is removed afterwards (STORE, Installed, *Remove*; the store administrator withdraws a package with `DELETE /v1/packages/<name>`).
