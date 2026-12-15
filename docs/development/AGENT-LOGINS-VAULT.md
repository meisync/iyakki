# Agent logins in the vault (KI-3938)

Owner decision 2026-12-03: the Claude Code and GitHub Copilot logins live in the person's vault, not in plain files in the home folder. This page is the design as built and says what is verified and what is not.

## What the vendors do (the problem)

* Claude Code on Linux writes `~/.claude/.credentials.json`, mode 0600: the OAuth access and refresh token. With `CLAUDE_CONFIG_DIR` set, the file is read from and written to that folder instead.
* Copilot, with no keychain, writes the token into `~/.copilot/config.json`, mode 0600.
* Both files are readable by any program running as the same account, and are copied with the home folder or the data partition.

## Verified from the vendor's own page (code.claude.com/docs/en/authentication, read 2026-12-03)

* Credentials are `~/.claude/.credentials.json` (0600) on Linux; "If you've set the `CLAUDE_CONFIG_DIR` environment variable, Claude Code keeps the `.credentials.json` file under that directory instead."
* `CLAUDE_CODE_OAUTH_TOKEN` is a long-lived (one year) token from `claude setup-token`, a different login (not saved anywhere by the program, no Remote Control, no claude.ai connectors). It is NOT used here: the login the person already does (`claude auth login`) is the one that is kept.
* Precedence of credentials and the env variables in the page are as documented; this design only uses `CLAUDE_CONFIG_DIR`.

## NOT verified (said plainly)

* The page does not say whether a refreshed access token is written back to `.credentials.json` during a run, nor where `.claude.json` is kept under `CLAUDE_CONFIG_DIR`. The design does not depend on it: whatever is in the credential file when the run ends and differs from what the vault held goes back to the vault, and every non-credential entry the program made or rewrote in the run folder is copied back to the person's own `.claude` folder.
* No real login was used anywhere in the tests (fake tokens, fake programs). The lead checks the real behaviour on a real machine (see the manual check in the lane report).
* Signing out: with the login in the vault the vendor's `claude auth logout` finds no credential in the home folder, so the token is NOT revoked at the vendor. It is removed from the vault and the file. The person can revoke it at claude.ai. (Open item: run the vendor's logout inside a private run folder first.)

## Design

### Where it lives

* `crates/iyakki-extagentx/src/vaultlogin.rs`: the pure part (vault trait `CredVault`, `move_to_vault`, `RunFolder`, `for_run`, `forget`, consent, migration, the words). No log, no audit.
* `crates/iyakki-agent/src/extagent/vaultcred.rs`: the core's side (the person's vault as a `CredVault`, `run_root()` = `/run/iyakki/agent-logins`, memory-backed on the device).
* Wiring: `extagent/facet.rs` (every chat run), `scene/agentchat.rs` (TALES pictures through Claude Code), `cli.rs` (`claude` typed in the terminal tile), `services.rs` (status flag + stale sweep at start), `iyakki-shared` `ExternalAgent::auth_from_vault` (the status).
* The screen: `iyakki-apps/src/agent_login.rs` (consent buttons after a login, sign-out), the Agents page (`iyakki-app-settings-agents`: "Move login to vault" and two chat tools).

### A. Copilot

After a login the token is moved into the vault entry `github-copilot` and scrubbed from the config file (the other settings stay, mode 0600). Every Copilot start gets the token through `COPILOT_GITHUB_TOKEN` for that process only (`Services::agent_vault_token`, existing).

### B. Claude Code

* After a login the whole credential file is stored in the vault entry `claude-code` and the plain file is overwritten with zeros and removed. The rest of `~/.claude` (settings, projects, sessions) stays.
* Every start (chat run, TALES, the terminal tile's `claude`) gets a private folder `<run_root>/run-<pid>-<n>` (mode 0700) as its `CLAUDE_CONFIG_DIR`. In it: `.credentials.json` (0600, from the vault) and a symlink for every other entry of the person's `.claude`, so settings and `--resume` sessions work as before.
* When the run ends (or the request is dropped on any path, including a panic) the folder is finished: a changed credential is written back to the vault (only valid non-empty JSON; a damaged file never replaces the entry), files the program made or rewrote are copied back to the real `.claude` folder, the credential is overwritten and the folder removed.
* A crash of the whole core leaves a folder behind; at start `sweep_stale` removes every `run-*` folder whose program is not this one and not running.
* If the vault holds no login the program is started as before (a plain file, or none: the program says so itself). With an API key chosen for the agent (Settings → Agents) no login of the person's is used at all.

### C. Locked vault, missing entry, logout

* A locked vault with no plain file to fall back on: the run is not started; the person reads "Claude Code's login is kept in your vault, and the vault is locked: unlock the vault: sign in with your password." (after a resume without the password the vault stays locked until the password is typed).
* No entry and no file: the program is asked as before and says "sign in".
* Logout removes the vault entry and the plain file (also when the vault is locked the plain file goes and the entry's removal is asked again in words).

### D. Existing plain logins

Moved once, on the person's yes: the "Move login to vault" button on the Agents page (asks), or the chat tool `agents_login_move` (asks). Nothing moves silently. The yes also counts as the consent for later logins.

### The consent

After a login, when the person was never asked, the dialog asks one line: keep this login in the vault? Yes moves it and remembers `yes` (vault entry `agent-logins`); no leaves the file and remembers `no`. Later logins follow the answer without asking. A locked vault says how to unlock instead of asking (no consent can be stored).

### E. No token in words

Every sentence is fixed text; a failure never prints a vault error (which could name something) or a path of a login file. Audit lines: `agent.login.vault <agent> imported|locked`, `agents.login.move <agent>`, `agent.logout <agent> ok|failed`. A test walks every sentence with fake tokens in play.

## What stays plain, and why

* While a Claude Code run is going, its credential is in the run folder (0700, memory-backed on the device) and in the process's memory. The program needs a file; the folder is private to the account and exists for the run only. Any program of the same account could read it during the run: this narrows the window from "always" to "while a run is going"; it does not close it.
* A person who answers no keeps a plain file.
* A person on an API key chosen in Settings → Agents has no login file at all (the key comes from the vault).
* The vendor-side token of a signed-out vault login is not revoked (see above).
* Copilot's token is passed as an environment variable of the process; the same account can read `/proc/<pid>/environ` of its own process. Same limit as before this change.

## Chat tools (every feature reachable by chat)

* `agents_login_status` (free): "Claude Code login: in the vault / in a plain file ... / none / not known (vault locked)", the same for Copilot.
* `agents_login_move` (asks): moves one agent's plain login into the vault.

## Files and removal

To remove the feature: delete `vaultlogin.rs`, `vaultcred.rs`, the `claude_folder` field and its three callers, `auth_from_vault`, the consent buttons and the two tools. Nothing else depends on them.
