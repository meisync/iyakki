# Copilot cloud agent: set it up and try a first task (F-SDK-5950)

This is how IYAKKI hands a Board row to GitHub's Copilot coding agent and brings the result back for you to review. Nothing here merges anything for you, and IYAKKI never pushes your real repository anywhere.

## How it works, in plain words

1. You keep a **private mirror** repository on GitHub. It holds ONE fresh commit of the tree (no history). Your real origin stays the private Gitea.
2. On a Board row you press **Assign to Copilot cloud agent**. A card shows the exact text that will be sent and asks. Only after your yes, IYAKKI creates an **issue** on the mirror (the text, the row id, and a first line that says it comes from IYAKKI) and assigns it to Copilot.
3. Copilot works on the mirror and opens a **pull request** there. The Agents view of the Board shows: queued, working, PR opened (number, branch, lines added and removed, checks), done, failed or stopped, the time spent, and premium requests only when GitHub gives them (otherwise it says "not shown by GitHub"; nothing is guessed).
4. The pull request comes into the **Git app** as a read-only diff with the label "From Copilot, mirror PR #N" (open the clone, More, "Copilot, mirror PR #N"). **Apply to my branch** is a separate yes: it puts the patch on a NEW local branch `copilot/pr-N` of the clone, built from where the clone is. Your current branch and files are not touched. Nothing is pushed.
5. You merge, or not, yourself, in your own tools.

What does NOT happen: no file contents are sent from the Board button (only the row's own words: id, title, notes, tests, file names, acceptance lines). A private-detail check (the same rules as the public export's `personal-scan.sh`) and a secret check (vault values, your GitHub token, token-looking strings, private-key blocks) run on the outgoing text first; a hit refuses the send with "Not sent: ..." and never prints what matched.

## One-time setup

### 1. The mirror repository (the lead does this, once)

- Create a **private** repository, for example `meisync/iyakki-agent-mirror`.
- Push ONE commit of the tree to it (a fresh repository with a single commit, no history). Do the personal-detail scan on the tree first: `dist/release/personal-scan.sh <folder>`.
- Do not mirror secrets, keys or the signing key.

### 2. Turn on the Copilot coding agent for the mirror

- Your Copilot plan must include the coding agent (Copilot Pro+ or Business/Enterprise; for an organisation an owner must enable it).
- Organisation repository: Organization settings, Copilot, Policies, enable "Copilot coding agent"; then Repository settings, Copilot, Coding agent, allow it for the mirror.
- Personal repository: Settings, Copilot, Coding agent, enable it for the repository.
- Read GitHub's own page "About Copilot coding agent" if the menu names differ: GitHub moves them.

### 3. Choose the Claude model

The app cannot choose it. In your Copilot settings on GitHub (Settings, Copilot, and the model picker of the coding agent) pick the Claude model you want. IYAKKI never sends a `model`.

### 4. Sign in to GitHub in IYAKKI (a token in the vault)

Settings, Git connections, add a connection for `github.com` with a **token**. The route needs a user token (a fine-grained personal access token or a classic one): fine-grained needs read on metadata and read and write on **actions, contents, issues and pull requests** for the mirror repository (GitHub's documented set for assigning the agent through the issues API); classic needs the `repo` scope. A GitHub App server token does not work for this. The token stays in your vault, goes only in the `Authorization` header, and is never printed or logged.

### 5. Name the mirror in IYAKKI

Chat: ask the assistant to set the mirror: tool `agents_mirror_set` with `meisync/iyakki-agent-mirror` (it asks you first). `agents_mirror_status` reads it back. The setting is `agent.mirror_repo` in Settings, Agents; empty means the route is off, and the Board button says why.

### 6. Optional: the private-detail denylist

The scan reads your own denylist (one fixed string per line) from `$IYAKKI_PUBLIC_DENYLIST`, else `~/.config/iyakki/public-denylist.txt` inside your account's home. Without a file only the generic checks run (your home path, other people's home paths, other e-mail addresses, token shapes).

## Try a first task from the Board

1. Open the Board (the AI IDE's Board tab). Pick a **ready** row (not done, not waiting on another row) that is small and well written: its title, tests and acceptance lines are what Copilot reads.
2. Open the row. Press **Assign to Copilot cloud agent**. If the button is off, its reason is shown (no mirror set, or GitHub not signed in).
3. Read the card: the task text, where it goes, what comes back. Say yes (Enter) or no (Esc). Nothing is sent before the yes.
4. Open the **Agents** view: the new agent (`cc-<issue number>`) shows its state. The core looks at GitHub at most every 30 seconds per task. **Stop** (it asks) comments, unassigns Copilot, closes the issue and any open pull request on the mirror; GitHub documents no cancel call, so a session already running may take a moment to end.
5. When the state says "PR opened", open the Git app, open the clone, **More**, **Copilot, mirror PR #N**. Read the diff. Press **Apply to my branch** only if you want it locally.
6. By chat: `board_assign_targets`, `board_assign` (agent `copilot-cloud`), `board_agents`, `board_agent_do` (stop), `git_copilot_results`, `git_copilot_apply`.

## Where the cost shows

- GitHub: your account, Settings, Billing and licensing, Premium requests (usage by model and by day). The coding agent uses premium requests; a plan has a monthly allowance and extra requests may cost money. Read your own plan's numbers there.
- IYAKKI shows premium requests on the task only when GitHub's agent tasks API (a public preview) returns them, otherwise "premium requests: not shown by GitHub".

## What was read to build this (docs.github.com, 2026-12-04)

- Assign an issue to the agent through the REST API: `POST /repos/{owner}/{repo}/issues` with `"assignees": ["copilot-swe-agent[bot]"]` and `"agent_assignment": {"target_repo": "OWNER/REPO", "base_branch", "custom_instructions", "custom_agent", "model"}`, headers `Accept: application/vnd.github+json` and `X-GitHub-Api-Version: 2022-11-28`; user tokens only. Page: `https://docs.github.com/en/copilot/how-tos/use-copilot-agents/cloud-agent/use-cloud-agent-via-the-api`. The same page documents the GraphQL way (`suggestedActors(capabilities: [CAN_BE_ASSIGNED])`, `replaceActorsForAssignable` with the `agentAssignment` input and the header `GraphQL-Features: coding_agent_model_selection`); this build uses the REST way and leaves `model` out.
- Agent tasks API (public preview, `X-GitHub-Api-Version: 2026-03-10`, "Agent tasks" read permission on a fine-grained token): `GET /agents/repos/{owner}/{repo}/tasks` and `.../tasks/{id}`; states queued, in_progress, completed, failed, idle, waiting_for_user, timed_out, cancelled; sessions carry `usage` (`premium_requests` or `ai_credits`). Page: `https://docs.github.com/en/rest/agent-tasks/agent-tasks`. No cancel call is documented, hence the comment, unassign and close for Stop.
- Issue timeline, pulls and check runs are ordinary REST (`GET .../issues/{n}/timeline`, `.../pulls/{n}` with the `application/vnd.github.v3.diff` media type, `.../commits/{sha}/check-runs`). The timeline events `copilot_work_started`, `copilot_work_finished` and `copilot_work_finished_failure` and the Copilot comment with the session link are what the real run must confirm (see Manual below).

## What only a real run can show (Manual, the lead and the owner)

- That `POST .../issues` with the assignee really starts a session on the mirror with the owner's token and plan, and that the response lists the agent as an assignee (IYAKKI accepts any login starting with `copilot`).
- The exact timeline event names and where the session link appears in a real task; IYAKKI reads `copilot_work_*` events and a Copilot comment containing `https://github.com/copilot/...`. If the real names differ the state still falls back to Queued/Working from the pull request, but fix the names in `crates/iyakki-agent/src/copilot_cloud/mod.rs` (`Events::read`).
- Premium requests on the card (the preview API may not match a task to its pull request).
- Applying a real pull request's patch (the mirror's one commit is a copy of the tree at the time: a patch fits only while the real branch has not moved away from those files).

## Remaining after tonight

Apply uses the pull request's patch, not a fetch of its branch from the mirror (a fetch would need git credentials for GitHub in the core). The fleet and model router choosing the agent is a separate row.
